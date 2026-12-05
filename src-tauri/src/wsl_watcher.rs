use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

use crate::proc_exec::{decode_wsl_output, exec_raw, EXEC_TIMEOUT};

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
ip -4 addr show eth0 2>/dev/null | grep -oE 'inet [0-9]+\.[0-9]+\.[0-9]+\.[0-9]+' | awk '{print $2}' | head -n1
echo "__TCP4__"
cat /proc/net/tcp 2>/dev/null
echo "__TCP6__"
cat /proc/net/tcp6 2>/dev/null
echo "__SS__"
ss -tlnp 2>/dev/null || netstat -tlnp 2>/dev/null || true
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

pub fn parse_ss_process_names(raw: &str) -> HashMap<u16, String> {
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
                if !proc_name.is_empty() {
                    map.entry(port).or_insert_with(|| proc_name.to_string());
                }
            }
        }
    }
    map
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

pub fn parse_distro_probe_output(distro: &str, raw: &str) -> (WslDistroInfo, Vec<WslSocketInfo>) {
    let mut eth0_raw = String::new();
    let mut tcp4_raw = String::new();
    let mut tcp6_raw = String::new();
    let mut ss_raw = String::new();
    let mut section = "";

    for line in raw.lines() {
        match line.trim() {
            "__ETH0__" => section = "eth0",
            "__TCP4__" => section = "tcp4",
            "__TCP6__" => section = "tcp6",
            "__SS__" => section = "ss",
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
                _ => {}
            },
        }
    }

    let ip_opt = eth0_raw
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .map(|l| l.to_string());
    let ip_ref = ip_opt.as_deref();

    let mut parsed = parse_proc_net_tcp(&tcp4_raw, false, ip_ref);
    parsed.extend(parse_proc_net_tcp(&tcp6_raw, true, ip_ref));
    let merged = merge_bind_scopes(parsed);
    let proc_names = parse_ss_process_names(&ss_raw);

    let wsl_ip = ip_opt.clone().unwrap_or_default();
    let sockets: Vec<WslSocketInfo> = merged
        .into_iter()
        .map(|(port, bind_scope)| WslSocketInfo {
            distro: distro.to_string(),
            port,
            bind_scope,
            process_name: proc_names.get(&port).cloned(),
            wsl_ip: wsl_ip.clone(),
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
        let (out_opt, detail) = exec_raw(
            &["wsl", "-d", &distro, "--", "sh", "-c", SINGLE_DISTRO_PROBE_SCRIPT],
            EXEC_TIMEOUT,
        );
        match out_opt {
            Some(bytes) => {
                let text = decode_wsl_output(&bytes);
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
            cmd.args(["-d", &primary, "--", "sh", "-c", STREAM_WATCH_SCRIPT]);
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
    fn parses_ss_process_names_and_full_probe() {
        let probe = "\
__ETH0__
172.24.10.2
__TCP4__
   0: 0100007F:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 11
__TCP6__
__SS__
LISTEN 0 511 127.0.0.1:5173 0.0.0.0:* users:((\"node\",pid=42,fd=19))
";
        let (info, sockets) = parse_distro_probe_output("Ubuntu", probe);
        assert_eq!(info.ip.as_deref(), Some("172.24.10.2"));
        assert_eq!(sockets.len(), 1);
        assert_eq!(sockets[0].port, 5173);
        assert_eq!(sockets[0].bind_scope, WslBindScope::Loopback);
        assert_eq!(sockets[0].process_name.as_deref(), Some("node"));
    }
}
