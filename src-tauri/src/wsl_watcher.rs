use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

use crate::proc_exec::{decode_wsl_output, exec_raw, exec_with_stdin, EXEC_TIMEOUT};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
use crate::proc_exec::CREATE_NO_WINDOW;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WslBindScope {
    Any,
    Loopback,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ServiceCategory {
    Frontend,
    Docker,
    Backend,
    Database,
    AiTools,
    Other,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WatcherStatus {
    Running,
    Sleeping,
    Paused,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WslDistroInfo {
    pub name: String,
    pub ip: Option<String>,
    pub running: bool,
    pub port_count: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WslSocketInfo {
    pub distro: String,
    pub port: u16,
    pub bind_scope: WslBindScope,
    pub process_name: Option<String>,
    pub framework: Option<String>,
    pub project_dir: Option<String>,
    pub wsl_ip: String,
}

#[derive(Clone, Debug, Default)]
pub struct WslScanResult {
    pub distros: Vec<WslDistroInfo>,
    pub sockets: Vec<WslSocketInfo>,
    pub logs: Vec<String>,
}

const SINGLE_DISTRO_PROBE_SCRIPT: &str = r#"
echo "__ETH0__"
ip -4 addr show eth0 2>/dev/null || true
echo "__TCP4__"
cat /proc/net/tcp 2>/dev/null
echo "__TCP6__"
cat /proc/net/tcp6 2>/dev/null
echo "__SS__"
ss_out=$(ss -tlnp 2>/dev/null || netstat -tlnp 2>/dev/null || true)
printf '%s\n' "$ss_out"
echo "__PROCS__"
for pid in $(printf '%s\n' "$ss_out" | grep -oE 'pid=[0-9]+' | cut -d= -f2 | sort -u); do
  cmd=$(tr '\0' ' ' < "/proc/$pid/cmdline" 2>/dev/null || true)
  cwd=$(basename "$(readlink -f "/proc/$pid/cwd" 2>/dev/null)" 2>/dev/null || true)
  printf '%s\t%s\t%s\n' "$pid" "$cwd" "$cmd"
done
"#;

const STREAM_WATCH_SCRIPT: &str = r#"
prev=""
while true; do
  ip=$(ip -4 addr show eth0 2>/dev/null | grep -oE 'inet [0-9]+\.[0-9]+\.[0-9]+\.[0-9]+' | awk '{print $2}' | head -n1)
  sig=$(awk '$4=="0A"{print $2}' /proc/net/tcp /proc/net/tcp6 2>/dev/null | sort -u | tr '\n' ',')
  cur="${ip}|${sig}"
  if [ "$cur" != "$prev" ]; then
    prev="$cur"
    echo "CHANGE"
  fi
  sleep 0.75
done
"#;

pub fn list_running_distros() -> Vec<String> {
    let (raw_opt, _) = exec_raw(&["wsl", "--list", "--running", "--quiet"], Duration::from_secs(4));
    let Some(bytes) = raw_opt else {
        return Vec::new();
    };
    decode_wsl_output(&bytes)
        .lines()
        .map(|l| l.trim().trim_matches('\0').to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub fn get_default_wsl_ip() -> Result<String, String> {
    let distros = list_running_distros();
    if distros.is_empty() {
        return Err("No running WSL2 distribution".to_string());
    }
    let scan = scan_running_distros();
    scan.distros
        .into_iter()
        .find_map(|d| d.ip)
        .ok_or_else(|| "Could not detect WSL IP from eth0".to_string())
}

fn parse_proc_ipv4(hex: &str) -> Option<Ipv4Addr> {
    if hex.len() != 8 {
        return None;
    }
    let raw = u32::from_str_radix(hex, 16).ok()?;
    Some(Ipv4Addr::from(raw.to_le_bytes()))
}

fn parse_proc_ipv6(hex: &str) -> Option<Ipv6Addr> {
    if hex.len() != 32 {
        return None;
    }
    let mut octets = [0u8; 16];
    for word_idx in 0..4 {
        let slice = &hex[word_idx * 8..(word_idx + 1) * 8];
        let val = u32::from_str_radix(slice, 16).ok()?;
        let le_bytes = val.to_le_bytes();
        octets[word_idx * 4..word_idx * 4 + 4].copy_from_slice(&le_bytes);
    }
    Some(Ipv6Addr::from(octets))
}

fn classify_v4_bind(ip: Ipv4Addr, eth0_ip: Option<&str>) -> WslBindScope {
    if ip.is_loopback() {
        return WslBindScope::Loopback;
    }
    if ip.is_unspecified() {
        return WslBindScope::Any;
    }
    if let Some(eth) = eth0_ip {
        if ip.to_string() == eth {
            return WslBindScope::Any;
        }
    }
    WslBindScope::Any
}

fn classify_v6_bind(ip: Ipv6Addr, eth0_ip: Option<&str>) -> WslBindScope {
    if ip.is_loopback() {
        return WslBindScope::Loopback;
    }
    if let Some(v4) = ip.to_ipv4_mapped() {
        return classify_v4_bind(v4, eth0_ip);
    }
    if ip.is_unspecified() {
        return WslBindScope::Any;
    }
    WslBindScope::Any
}

pub fn parse_proc_net_tcp(raw: &str, is_v6: bool, eth0_ip: Option<&str>) -> Vec<(u16, WslBindScope)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 4 || parts[0] == "sl" {
            continue;
        }
        // 0A == TCP_LISTEN
        if parts[3] != "0A" {
            continue;
        }
        let Some((addr_hex, port_hex)) = parts[1].split_once(':') else {
            continue;
        };
        let Ok(port) = u16::from_str_radix(port_hex, 16) else {
            continue;
        };
        if port == 0 {
            continue;
        }
        let scope = if is_v6 {
            match parse_proc_ipv6(addr_hex) {
                Some(ip) => classify_v6_bind(ip, eth0_ip),
                None => continue,
            }
        } else {
            match parse_proc_ipv4(addr_hex) {
                Some(ip) => classify_v4_bind(ip, eth0_ip),
                None => continue,
            }
        };
        out.push((port, scope));
    }
    out
}

pub fn parse_ss_process_info(raw: &str) -> HashMap<u16, (String, Option<u32>)> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        if !line.to_uppercase().contains("LISTEN") && !line.contains("users:") {
            continue;
        }
        let mut found_port: Option<u16> = None;
        for part in line.split_whitespace() {
            let port_str = if part.starts_with('[') {
                part.split(']').nth(1).unwrap_or("").trim_start_matches(':')
            } else if let Some(pos) = part.rfind(':') {
                &part[pos + 1..]
            } else {
                continue;
            };
            let digits: String = port_str.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(p) = digits.parse::<u16>() {
                if p > 0 {
                    found_port = Some(p);
                    break;
                }
            }
        }
        let Some(port) = found_port else {
            continue;
        };
        if let Some(start) = line.find("((\"") {
            let rest = &line[start + 3..];
            if let Some(end) = rest.find('"') {
                let proc_name = rest[..end].trim();
                let pid = rest[end..].find("pid=").and_then(|pos| {
                    let after = &rest[end + pos + 4..];
                    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                    digits.parse::<u32>().ok()
                });
                if !proc_name.is_empty() {
                    map.entry(port).or_insert_with(|| (proc_name.to_string(), pid));
                }
            }
        }
    }
    map
}

pub fn parse_procs_table(raw: &str) -> HashMap<u32, (Option<String>, Option<String>)> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let mut parts = line.splitn(3, '\t');
        let Some(pid_str) = parts.next() else {
            continue;
        };
        let Ok(pid) = pid_str.trim().parse::<u32>() else {
            continue;
        };
        let cwd = parts
            .next()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != "/");
        let cmdline = parts
            .next()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        map.insert(pid, (cwd, cmdline));
    }
    map
}

pub fn detect_framework(proc_name: Option<&str>, cmdline: Option<&str>, port: u16) -> Option<String> {
    let combined = format!(
        "{} {}",
        proc_name.unwrap_or_default().to_lowercase(),
        cmdline.unwrap_or_default().to_lowercase()
    );
    let known: &[(&str, &str)] = &[
        ("vite", "vite"),
        ("next-server", "next"),
        ("next dev", "next"),
        (".bin/next", "next"),
        ("nuxt", "nuxt"),
        ("webpack", "webpack"),
        ("astro", "astro"),
        ("rsbuild", "rsbuild"),
        ("storybook", "storybook"),
        ("parcel", "parcel"),
        ("ng serve", "angular"),
        ("@angular/cli", "angular"),
        ("svelte-kit", "svelte"),
        ("remix", "remix"),
        ("ollama", "ollama"),
        ("comfyui", "comfyui"),
        ("jupyter", "jupyter"),
        ("ipykernel", "jupyter"),
        ("gradio", "gradio"),
        ("streamlit", "streamlit"),
        ("vllm", "vllm"),
        ("llama-server", "llama.cpp"),
        ("llama.cpp", "llama.cpp"),
        ("open-webui", "open-webui"),
        ("tensorboard", "tensorboard"),
        ("prometheus", "prometheus"),
        ("grafana", "grafana"),
        ("uvicorn", "uvicorn"),
        ("fastapi", "fastapi"),
        ("flask", "flask"),
        ("manage.py runserver", "django"),
        ("django", "django"),
        ("gunicorn", "gunicorn"),
        ("hypercorn", "hypercorn"),
        ("spring-boot", "spring"),
        ("nestjs", "nestjs"),
        ("express", "express"),
        ("fastify", "fastify"),
        ("artisan serve", "laravel"),
        ("php-fpm", "php-fpm"),
        ("rails", "rails"),
        ("dotnet", "dotnet"),
        ("nginx", "nginx"),
        ("caddy", "caddy"),
        ("traefik", "traefik"),
        ("haproxy", "haproxy"),
        ("postgres", "postgres"),
        ("redis", "redis"),
        ("mysqld", "mysql"),
        ("mariadb", "mysql"),
        ("mongod", "mongodb"),
        ("elasticsearch", "elasticsearch"),
        ("clickhouse", "clickhouse"),
        ("rabbitmq", "rabbitmq"),
        ("kafka", "kafka"),
        ("minio", "minio"),
        ("qdrant", "qdrant"),
        ("milvus", "milvus"),
    ];
    for &(needle, label) in known {
        if combined.contains(needle) {
            return Some(label.to_string());
        }
    }
    match port {
        5432 => Some("postgres".to_string()),
        3306 => Some("mysql".to_string()),
        6379 => Some("redis".to_string()),
        27017 => Some("mongodb".to_string()),
        9200 => Some("elasticsearch".to_string()),
        5672 => Some("rabbitmq".to_string()),
        9092 => Some("kafka".to_string()),
        8123 => Some("clickhouse".to_string()),
        11434 => Some("ollama".to_string()),
        8188 => Some("comfyui".to_string()),
        8888 => Some("jupyter".to_string()),
        7860 => Some("gradio".to_string()),
        8501 => Some("streamlit".to_string()),
        9090 => Some("prometheus".to_string()),
        _ => None,
    }
}

pub fn classify_service_category(
    framework: Option<&str>,
    process_name: Option<&str>,
    docker_name: Option<&str>,
    port: u16,
) -> ServiceCategory {
    let fw = framework.unwrap_or_default().to_lowercase();
    let proc_lc = process_name.unwrap_or_default().to_lowercase();
    let docker_lc = docker_name.unwrap_or_default().to_lowercase();
    let haystack = format!("{fw} {proc_lc} {docker_lc}");

    let db_keywords = [
        "postgres",
        "mysql",
        "mariadb",
        "redis",
        "mongo",
        "elastic",
        "clickhouse",
        "rabbit",
        "kafka",
        "minio",
        "qdrant",
        "milvus",
        "sqlite",
        "pgadmin",
    ];
    let db_ports = [5432, 3306, 6379, 27017, 9200, 5672, 9092, 8123];
    if db_ports.contains(&port) || db_keywords.iter().any(|k| haystack.contains(k)) {
        return ServiceCategory::Database;
    }

    let frontend_keywords = [
        "vite",
        "next",
        "nuxt",
        "webpack",
        "astro",
        "rsbuild",
        "storybook",
        "parcel",
        "angular",
        "svelte",
        "remix",
    ];
    if frontend_keywords.iter().any(|k| haystack.contains(k)) {
        return ServiceCategory::Frontend;
    }

    let ai_keywords = [
        "ollama",
        "comfyui",
        "jupyter",
        "gradio",
        "streamlit",
        "vllm",
        "llama",
        "webui",
        "tensorboard",
        "prometheus",
        "grafana",
        "dify",
    ];
    let ai_ports = [11434, 8188, 8888, 7860, 8501, 9090];
    if ai_ports.contains(&port) || ai_keywords.iter().any(|k| haystack.contains(k)) {
        return ServiceCategory::AiTools;
    }

    let backend_keywords = [
        "uvicorn",
        "fastapi",
        "flask",
        "django",
        "gunicorn",
        "hypercorn",
        "spring",
        "nestjs",
        "express",
        "fastify",
        "laravel",
        "php-fpm",
        "rails",
        "dotnet",
        "nginx",
        "caddy",
        "traefik",
        "haproxy",
        "python",
        "java",
    ];
    if backend_keywords.iter().any(|k| haystack.contains(k))
        || matches!(proc_lc.as_str(), "go" | "ruby" | "php")
    {
        return ServiceCategory::Backend;
    }

    if docker_name.is_some() || proc_lc == "docker-proxy" {
        return ServiceCategory::Docker;
    }

    ServiceCategory::Other
}

pub fn merge_bind_scopes(entries: impl IntoIterator<Item = (u16, WslBindScope)>) -> BTreeMap<u16, WslBindScope> {
    let mut merged: BTreeMap<u16, WslBindScope> = BTreeMap::new();
    for (port, scope) in entries {
        merged
            .entry(port)
            .and_modify(|existing| {
                if scope == WslBindScope::Any {
                    *existing = WslBindScope::Any;
                }
            })
            .or_insert(scope);
    }
    merged
}

pub fn extract_eth0_ipv4(raw: &str) -> Option<String> {
    for line in raw.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if let Some(pos) = tokens.iter().position(|&t| t == "inet") {
            if let Some(addr_tok) = tokens.get(pos + 1) {
                let ip_part = addr_tok.split('/').next().unwrap_or(addr_tok);
                if let Ok(ip) = ip_part.parse::<Ipv4Addr>() {
                    if !ip.is_loopback() && !ip.is_unspecified() {
                        return Some(ip.to_string());
                    }
                }
            }
        }
        for tok in tokens {
            let ip_part = tok.split('/').next().unwrap_or(tok);
            if let Ok(ip) = ip_part.parse::<Ipv4Addr>() {
                if !ip.is_loopback() && !ip.is_unspecified() {
                    return Some(ip.to_string());
                }
            }
        }
    }
    None
}

pub fn parse_distro_probe_output(distro: &str, raw: &str) -> (WslDistroInfo, Vec<WslSocketInfo>) {
    let mut eth0_raw = String::new();
    let mut tcp4_raw = String::new();
    let mut tcp6_raw = String::new();
    let mut ss_raw = String::new();
    let mut procs_raw = String::new();
    let mut section = "";

    for line in raw.lines() {
        match line.trim() {
            "__ETH0__" => section = "eth0",
            "__TCP4__" => section = "tcp4",
            "__TCP6__" => section = "tcp6",
            "__SS__" => section = "ss",
            "__PROCS__" => section = "procs",
            _ => match section {
                "eth0" => {
                    eth0_raw.push_str(line);
                    eth0_raw.push('\n');
                }
                "tcp4" => {
                    tcp4_raw.push_str(line);
                    tcp4_raw.push('\n');
                }
                "tcp6" => {
                    tcp6_raw.push_str(line);
                    tcp6_raw.push('\n');
                }
                "ss" => {
                    ss_raw.push_str(line);
                    ss_raw.push('\n');
                }
                "procs" => {
                    procs_raw.push_str(line);
                    procs_raw.push('\n');
                }
                _ => {}
            },
        }
    }

    let ip_opt = extract_eth0_ipv4(&eth0_raw);
    let ip_ref = ip_opt.as_deref();

    let mut parsed = parse_proc_net_tcp(&tcp4_raw, false, ip_ref);
    parsed.extend(parse_proc_net_tcp(&tcp6_raw, true, ip_ref));
    let merged = merge_bind_scopes(parsed);
    let proc_info = parse_ss_process_info(&ss_raw);
    let procs_table = parse_procs_table(&procs_raw);

    let wsl_ip = ip_opt.clone().unwrap_or_default();
    let sockets: Vec<WslSocketInfo> = merged
        .into_iter()
        .map(|(port, bind_scope)| {
            let (process_name, pid) = proc_info
                .get(&port)
                .map(|(n, p)| (Some(n.clone()), *p))
                .unwrap_or((None, None));
            let (project_dir, cmdline) = pid
                .and_then(|p| procs_table.get(&p))
                .cloned()
                .unwrap_or((None, None));
            let framework = detect_framework(process_name.as_deref(), cmdline.as_deref(), port);
            WslSocketInfo {
                distro: distro.to_string(),
                port,
                bind_scope,
                process_name,
                framework,
                project_dir,
                wsl_ip: wsl_ip.clone(),
            }
        })
        .collect();

    let info = WslDistroInfo {
        name: distro.to_string(),
        ip: ip_opt,
        running: true,
        port_count: sockets.len(),
    };
    (info, sockets)
}

pub fn scan_running_distros() -> WslScanResult {
    let running = list_running_distros();
    if running.is_empty() {
        return WslScanResult {
            distros: Vec::new(),
            sockets: Vec::new(),
            logs: vec!["[WSL watcher] no running WSL2 distros (sleeping)".to_string()],
        };
    }

    let mut result = WslScanResult::default();
    for distro in running {
        let (out_opt, detail) = exec_with_stdin(
            &["wsl", "-d", &distro, "--", "sh", "-s"],
            SINGLE_DISTRO_PROBE_SCRIPT,
            EXEC_TIMEOUT,
        );
        match out_opt {
            Some(text) => {
                let (info, sockets) = parse_distro_probe_output(&distro, &text);
                result.logs.push(format!(
                    "[WSL probe] `{distro}` ({}) -> {} sockets",
                    info.ip.as_deref().unwrap_or("no-ip"),
                    sockets.len()
                ));
                result.distros.push(info);
                result.sockets.extend(sockets);
            }
            None => {
                result
                    .logs
                    .push(format!("[WSL probe] `{distro}` failed: {detail}"));
            }
        }
    }
    result
}

pub fn spawn_wsl_watcher(
    tx: mpsc::Sender<()>,
    paused: Arc<AtomicBool>,
    quitting: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        while !quitting.load(Ordering::SeqCst) {
            if paused.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }

            let running = list_running_distros();
            if running.is_empty() {
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }

            let primary = running[0].clone();
            let mut cmd = Command::new("wsl");
            cmd.args(["-d", &primary, "--", "sh", "-s"]);
            cmd.stdin(Stdio::piped());
            cmd.stdout(Stdio::piped());
            cmd.stderr(Stdio::null());
            #[cfg(target_os = "windows")]
            cmd.creation_flags(CREATE_NO_WINDOW);

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(_) => {
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            };

            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(STREAM_WATCH_SCRIPT.as_bytes());
            }

            let stdout = child.stdout.take();
            let q_clone = quitting.clone();
            let p_clone = paused.clone();

            if let Some(out) = stdout {
                let reader = BufReader::new(out);
                for line_res in reader.lines() {
                    if q_clone.load(Ordering::SeqCst) || p_clone.load(Ordering::SeqCst) {
                        let _ = child.kill();
                        break;
                    }
                    match line_res {
                        Ok(line) if line.trim() == "CHANGE" => {
                            let _ = tx.try_send(());
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
            }

            let _ = child.kill();
            let _ = child.wait();
            if !quitting.load(Ordering::SeqCst) {
                let _ = tx.try_send(());
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_net_tcp_v4_and_v6_scopes() {
        let raw_v4 = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 12345
   1: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 12346
   2: 0100007F:0BB8 00000000:0000 01 00000000:00000000 00:00000000 00000000  1000        0 12347
";
        let v4 = parse_proc_net_tcp(raw_v4, false, Some("172.24.10.2"));
        // 0x1435 = 5173 (0.0.0.0 -> Any), 0x1F90 = 8080 (127.0.0.1 -> Loopback), 0x0BB8 state 01 ignored
        assert_eq!(v4, vec![(5173, WslBindScope::Any), (8080, WslBindScope::Loopback)]);

        let raw_v6 = "\
  sl  local_address                         remote_address                        st
   0: 00000000000000000000000001000000:1F91 00000000000000000000000000000000:0000 0A
   1: 00000000000000000000000000000000:1F90 00000000000000000000000000000000:0000 0A
";
        let v6 = parse_proc_net_tcp(raw_v6, true, Some("172.24.10.2"));
        // 0x1F91 = 8081 (::1 -> Loopback), 0x1F90 = 8080 (:: -> Any)
        assert_eq!(v6, vec![(8081, WslBindScope::Loopback), (8080, WslBindScope::Any)]);

        let merged = merge_bind_scopes(v4.into_iter().chain(v6));
        assert_eq!(merged.get(&5173), Some(&WslBindScope::Any));
        assert_eq!(merged.get(&8080), Some(&WslBindScope::Any));
        assert_eq!(merged.get(&8081), Some(&WslBindScope::Loopback));
    }

    #[test]
    fn extracts_eth0_ipv4_from_ip_addr_or_plain_text() {
        let full = "\
2: eth0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500
    inet 172.29.193.135/20 brd 172.29.207.255 scope global eth0
       valid_lft forever preferred_lft forever
    inet 172.21.0.2/20 scope global eth0
";
        assert_eq!(extract_eth0_ipv4(full).as_deref(), Some("172.29.193.135"));
        assert_eq!(
            extract_eth0_ipv4("inet 172.29.193.135\n").as_deref(),
            Some("172.29.193.135")
        );
        assert_eq!(
            extract_eth0_ipv4("172.29.193.135\n").as_deref(),
            Some("172.29.193.135")
        );
    }

    #[test]
    fn parses_ss_process_names_and_full_probe() {
        let probe = "\
__ETH0__
172.24.10.2
__TCP4__
   0: 0100007F:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 11
__TCP6__
__SS__
LISTEN 0 511 127.0.0.1:5173 0.0.0.0:* users:((\"node\",pid=42,fd=19))
__PROCS__
42\tmy-web\tnode /home/user/my-web/node_modules/.bin/vite --host
";
        let (info, sockets) = parse_distro_probe_output("Ubuntu", probe);
        assert_eq!(info.ip.as_deref(), Some("172.24.10.2"));
        assert_eq!(sockets.len(), 1);
        assert_eq!(sockets[0].port, 5173);
        assert_eq!(sockets[0].bind_scope, WslBindScope::Loopback);
        assert_eq!(sockets[0].process_name.as_deref(), Some("node"));
        assert_eq!(sockets[0].framework.as_deref(), Some("vite"));
        assert_eq!(sockets[0].project_dir.as_deref(), Some("my-web"));
    }

    #[test]
    fn detects_frameworks_and_classifies_categories() {
        assert_eq!(
            detect_framework(Some("node"), Some("node /app/node_modules/.bin/vite"), 5173).as_deref(),
            Some("vite")
        );
        assert_eq!(detect_framework(Some("docker-proxy"), None, 5432).as_deref(), Some("postgres"));
        assert_eq!(detect_framework(Some("ollama"), Some("/usr/local/bin/ollama serve"), 11434).as_deref(), Some("ollama"));

        assert_eq!(
            classify_service_category(Some("vite"), Some("node"), None, 5173),
            ServiceCategory::Frontend
        );
        assert_eq!(
            classify_service_category(Some("postgres"), Some("docker-proxy"), Some("app-postgres-1"), 5432),
            ServiceCategory::Database
        );
        assert_eq!(
            classify_service_category(Some("fastapi"), Some("python3"), None, 8000),
            ServiceCategory::Backend
        );
        assert_eq!(
            classify_service_category(Some("ollama"), Some("ollama"), None, 11434),
            ServiceCategory::AiTools
        );
        assert_eq!(
            classify_service_category(None, Some("docker-proxy"), Some("custom-worker"), 9001),
            ServiceCategory::Docker
        );
        assert_eq!(
            classify_service_category(None, Some("custom-bin"), None, 7000),
            ServiceCategory::Other
        );
    }
}
