use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

use crate::proc_exec::{exec_debug, exec_with_stdin};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BatchSummary {
    pub succeeded: usize,
    pub failed: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SyncRuleTarget {
    pub listen_addr: String,
    pub listen_port: String,
    pub connect_port: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SyncSummary {
    pub updated: usize,
    pub failed: Vec<String>,
}

static NETSH_WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static IN_INTERNAL_WRITE: AtomicBool = AtomicBool::new(false);
static LAST_INTERNAL_WRITE_MS: AtomicU64 = AtomicU64::new(0);

fn write_lock() -> &'static Mutex<()> {
    NETSH_WRITE_LOCK.get_or_init(|| Mutex::new(()))
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn should_suppress_registry_event() -> bool {
    if IN_INTERNAL_WRITE.load(Ordering::SeqCst) {
        return true;
    }
    let last = LAST_INTERNAL_WRITE_MS.load(Ordering::SeqCst);
    last > 0 && now_epoch_ms().saturating_sub(last) < 600
}

struct InternalWriteGuard;

impl InternalWriteGuard {
    fn enter() -> Self {
        IN_INTERNAL_WRITE.store(true, Ordering::SeqCst);
        Self
    }
}

impl Drop for InternalWriteGuard {
    fn drop(&mut self) {
        LAST_INTERNAL_WRITE_MS.store(now_epoch_ms(), Ordering::SeqCst);
        IN_INTERNAL_WRITE.store(false, Ordering::SeqCst);
    }
}

pub fn parse_netsh(raw: &str) -> Vec<(String, String, String, String)> {
    let lines: Vec<&str> = raw.lines().collect();
    let mut start = 0;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with("---") {
            start = i + 1;
            break;
        }
        if t.to_lowercase().starts_with("address") {
            start = i + 1;
        }
    }
    lines[start..]
        .iter()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 4 && !parts[0].starts_with('-') {
                Some((
                    parts[0].to_string(),
                    parts[1].to_string(),
                    parts[2].to_string(),
                    parts[3].to_string(),
                ))
            } else {
                None
            }
        })
        .collect()
}

pub fn show_all_rules() -> (Vec<(String, String, String, String)>, Option<String>, String) {
    let (out, detail) = exec_debug(&["netsh", "interface", "portproxy", "show", "all"]);
    match out {
        Some(raw) => {
            let rules = parse_netsh(&raw);
            (rules, None, format!("[netsh] {detail}"))
        }
        None => {
            let log = format!("[netsh] failed: {detail}");
            let err = "netsh failed — ensure the app runs as Administrator".to_string();
            (Vec::new(), Some(err), log)
        }
    }
}

fn validate_addr(addr: &str) -> Result<String, String> {
    let trimmed = addr.trim();
    if trimmed == "*" {
        return Ok("*".to_string());
    }
    trimmed
        .parse::<Ipv4Addr>()
        .map(|ip| ip.to_string())
        .map_err(|_| format!("Invalid IPv4 address '{addr}'"))
}

fn batch_timeout(count: usize) -> Duration {
    let secs = ((count as u64) / 10 + 15).clamp(15, 60);
    Duration::from_secs(secs)
}

pub fn build_upsert_script(
    la: &str,
    lp: u16,
    ca: &str,
    cp: u16,
    exists: bool,
) -> Result<String, String> {
    let la_v = validate_addr(la)?;
    let ca_v = validate_addr(ca)?;
    if lp == 0 || cp == 0 {
        return Err("Ports must be between 1 and 65535".to_string());
    }
    let verb = if exists { "set" } else { "add" };
    Ok(format!(
        "interface portproxy {verb} v4tov4 listenaddress={la_v} listenport={lp} connectaddress={ca_v} connectport={cp}\nbye\n"
    ))
}

pub fn build_add_script(rules: &[(String, u16, String, u16)]) -> Result<String, String> {
    let mut script = String::new();
    for (la, lp, ca, cp) in rules {
        let la_v = validate_addr(la)?;
        let ca_v = validate_addr(ca)?;
        if *lp == 0 || *cp == 0 {
            return Err("Ports must be between 1 and 65535".to_string());
        }
        script.push_str(&format!(
            "interface portproxy add v4tov4 listenaddress={la_v} listenport={lp} connectaddress={ca_v} connectport={cp}\n"
        ));
    }
    script.push_str("bye\n");
    Ok(script)
}

pub fn build_delete_script(targets: &[(String, u16)]) -> Result<String, String> {
    let mut script = String::new();
    for (la, lp) in targets {
        let la_v = validate_addr(la)?;
        if *lp == 0 {
            return Err("Ports must be between 1 and 65535".to_string());
        }
        script.push_str(&format!(
            "interface portproxy delete v4tov4 listenaddress={la_v} listenport={lp}\n"
        ));
    }
    script.push_str("bye\n");
    Ok(script)
}

pub fn diff_added_rules(
    expected: &[(String, u16, String, u16)],
    actual: &[(String, String, String, String)],
) -> BatchSummary {
    let mut actual_map: HashMap<(String, String), (String, String)> = HashMap::new();
    for (la, lp, ca, cp) in actual {
        actual_map.insert((la.clone(), lp.clone()), (ca.clone(), cp.clone()));
    }
    let mut succeeded = 0usize;
    let mut failed = Vec::new();
    for (la, lp, ca, cp) in expected {
        let key = (la.clone(), lp.to_string());
        match actual_map.get(&key) {
            Some((aca, acp)) if aca == ca && acp == &cp.to_string() => succeeded += 1,
            _ => failed.push(format!("{la}:{lp} -> {ca}:{cp}")),
        }
    }
    BatchSummary { succeeded, failed }
}

pub fn diff_deleted_rules(
    targets: &[(String, u16)],
    actual: &[(String, String, String, String)],
) -> BatchSummary {
    let actual_set: HashSet<(String, String)> = actual
        .iter()
        .map(|(la, lp, _, _)| (la.clone(), lp.clone()))
        .collect();
    let mut succeeded = 0usize;
    let mut failed = Vec::new();
    for (la, lp) in targets {
        if !actual_set.contains(&(la.clone(), lp.to_string())) {
            succeeded += 1;
        } else {
            failed.push(format!("{la}:{lp}"));
        }
    }
    BatchSummary { succeeded, failed }
}

pub async fn upsert_rule(la: &str, lp: u16, ca: &str, cp: u16) -> Result<(), String> {
    let la_v = validate_addr(la)?;
    let ca_v = validate_addr(ca)?;
    if lp == 0 || cp == 0 {
        return Err("Ports must be between 1 and 65535".to_string());
    }

    let _guard = write_lock().lock().await;
    tokio::task::spawn_blocking(move || {
        let _internal = InternalWriteGuard::enter();
        let (existing, err, _) = show_all_rules();
        if let Some(e) = err {
            return Err(e);
        }
        let exists = existing
            .iter()
            .any(|(rla, rlp, _, _)| rla == &la_v && rlp == &lp.to_string());
        let script = build_upsert_script(&la_v, lp, &ca_v, cp, exists)?;
        let (res, detail) = exec_with_stdin(&["netsh"], &script, Duration::from_secs(15));
        let (actual, err2, _) = show_all_rules();
        if let Some(e) = err2 {
            return Err(format!("{e} ({detail})"));
        }
        let summary = diff_added_rules(&[(la_v, lp, ca_v, cp)], &actual);
        if summary.succeeded == 0 {
            if res.is_none() {
                return Err(detail);
            }
            return Err(summary.failed.join("; "));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("netsh upsert task failed: {e}"))?
}

pub async fn add_rules_batch(rules: &[(String, u16, String, u16)]) -> Result<BatchSummary, String> {
    if rules.is_empty() {
        return Ok(BatchSummary {
            succeeded: 0,
            failed: Vec::new(),
        });
    }
    let normalized: Vec<(String, u16, String, u16)> = rules
        .iter()
        .map(|(la, lp, ca, cp)| Ok((validate_addr(la)?, *lp, validate_addr(ca)?, *cp)))
        .collect::<Result<Vec<_>, String>>()?;
    let script = build_add_script(&normalized)?;
    let timeout = batch_timeout(normalized.len());

    let _guard = write_lock().lock().await;
    tokio::task::spawn_blocking(move || {
        let _internal = InternalWriteGuard::enter();
        let (res, detail) = exec_with_stdin(&["netsh"], &script, timeout);
        let (actual, err, _) = show_all_rules();
        if let Some(e) = err {
            return Err(format!("{e} ({detail})"));
        }
        let summary = diff_added_rules(&normalized, &actual);
        if res.is_none() && summary.succeeded == 0 {
            return Err(detail);
        }
        Ok(summary)
    })
    .await
    .map_err(|e| format!("netsh add batch task failed: {e}"))?
}

pub async fn delete_rules_batch(targets: &[(String, u16)]) -> Result<BatchSummary, String> {
    if targets.is_empty() {
        return Ok(BatchSummary {
            succeeded: 0,
            failed: Vec::new(),
        });
    }
    let normalized: Vec<(String, u16)> = targets
        .iter()
        .map(|(la, lp)| Ok((validate_addr(la)?, *lp)))
        .collect::<Result<Vec<_>, String>>()?;
    let script = build_delete_script(&normalized)?;
    let timeout = batch_timeout(normalized.len());

    let _guard = write_lock().lock().await;
    tokio::task::spawn_blocking(move || {
        let _internal = InternalWriteGuard::enter();
        let (res, detail) = exec_with_stdin(&["netsh"], &script, timeout);
        let (actual, err, _) = show_all_rules();
        if let Some(e) = err {
            return Err(format!("{e} ({detail})"));
        }
        let summary = diff_deleted_rules(&normalized, &actual);
        if res.is_none() && summary.succeeded == 0 {
            return Err(detail);
        }
        Ok(summary)
    })
    .await
    .map_err(|e| format!("netsh delete batch task failed: {e}"))?
}

pub async fn sync_rules_batch(
    targets: &[SyncRuleTarget],
    new_ip: &str,
) -> Result<SyncSummary, String> {
    let ip = new_ip
        .trim()
        .parse::<Ipv4Addr>()
        .map_err(|_| "Invalid IPv4 address".to_string())?
        .to_string();

    if targets.is_empty() {
        return Ok(SyncSummary {
            updated: 0,
            failed: Vec::new(),
        });
    }

    let parsed: Vec<(String, u16, u16)> = targets
        .iter()
        .map(|r| {
            let la = validate_addr(&r.listen_addr)?;
            let lp: u16 = r
                .listen_port
                .trim()
                .parse()
                .map_err(|_| format!("Invalid listen port '{}'", r.listen_port))?;
            let cp: u16 = r
                .connect_port
                .trim()
                .parse()
                .map_err(|_| format!("Invalid connect port '{}'", r.connect_port))?;
            Ok((la, lp, cp))
        })
        .collect::<Result<Vec<_>, String>>()?;

    let _guard = write_lock().lock().await;
    tokio::task::spawn_blocking(move || {
        let _internal = InternalWriteGuard::enter();
        let (existing, err, _) = show_all_rules();
        if let Some(e) = err {
            return Err(e);
        }
        let existing_keys: HashSet<(String, String)> = existing
            .into_iter()
            .map(|(la, lp, _, _)| (la, lp))
            .collect();

        let mut script = String::new();
        for (la, lp, cp) in &parsed {
            let verb = if existing_keys.contains(&(la.clone(), lp.to_string())) {
                "set"
            } else {
                "add"
            };
            script.push_str(&format!(
                "interface portproxy {verb} v4tov4 listenaddress={la} listenport={lp} connectaddress={ip} connectport={cp}\n"
            ));
        }
        script.push_str("bye\n");

        let timeout = batch_timeout(parsed.len());
        let (_, detail) = exec_with_stdin(&["netsh"], &script, timeout);

        let (actual, err2, _) = show_all_rules();
        if let Some(e) = err2 {
            return Err(format!("{e} ({detail})"));
        }
        let expected: Vec<(String, u16, String, u16)> = parsed
            .iter()
            .map(|(la, lp, cp)| (la.clone(), *lp, ip.clone(), *cp))
            .collect();
        let diff = diff_added_rules(&expected, &actual);
        Ok(SyncSummary {
            updated: diff.succeeded,
            failed: diff.failed,
        })
    })
    .await
    .map_err(|e| format!("netsh sync batch task failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_netsh_and_computes_diffs() {
        let raw = "\
Listen on ipv4:             Connect to ipv4:

Address         Port        Address         Port
--------------- ----------  --------------- ----------
0.0.0.0         5000        172.24.10.2     5000
0.0.0.0         5001        172.24.10.2     5001
";
        let actual = parse_netsh(raw);
        assert_eq!(actual.len(), 2);
        assert_eq!(actual[0].1, "5000");

        let expected = vec![
            ("0.0.0.0".into(), 5000, "172.24.10.2".into(), 5000),
            ("0.0.0.0".into(), 5002, "172.24.10.2".into(), 5002),
        ];
        let add_diff = diff_added_rules(&expected, &actual);
        assert_eq!(add_diff.succeeded, 1);
        assert_eq!(add_diff.failed, vec!["0.0.0.0:5002 -> 172.24.10.2:5002"]);

        let del_diff = diff_deleted_rules(
            &[("0.0.0.0".into(), 5000), ("0.0.0.0".into(), 5099)],
            &actual,
        );
        assert_eq!(del_diff.succeeded, 1);
        assert_eq!(del_diff.failed, vec!["0.0.0.0:5000"]);
    }

    #[test]
    fn builds_upsert_script_for_add_and_set() {
        let set_script = build_upsert_script("0.0.0.0", 5000, "172.24.10.2", 5000, true).unwrap();
        assert_eq!(
            set_script,
            "interface portproxy set v4tov4 listenaddress=0.0.0.0 listenport=5000 connectaddress=172.24.10.2 connectport=5000\nbye\n"
        );
        let add_script = build_upsert_script("*", 5001, "172.24.10.2", 5001, false).unwrap();
        assert_eq!(
            add_script,
            "interface portproxy add v4tov4 listenaddress=* listenport=5001 connectaddress=172.24.10.2 connectport=5001\nbye\n"
        );
    }
}
