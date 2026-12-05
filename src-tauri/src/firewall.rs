use std::collections::HashSet;
use crate::port_spec::{format_compact_port_spec, parse_port_spec, subtract_port_sets};
use crate::proc_exec::exec_debug;

pub const FIREWALL_PREFIX: &str = "WSLForward-";
pub const POLICY_FIREWALL_PREFIX: &str = "WSLForward-Policy-";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirewallRuleEntry {
    pub name: String,
    pub protocol: String,
    pub local_port: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FirewallMutation {
    Update { name: String, new_port_spec: String },
    Delete { name: String },
}

pub struct FirewallBitmap {
    ports: Box<[bool; 65536]>,
}

impl FirewallBitmap {
    pub fn from_rules(rules: &[FirewallRuleEntry]) -> Self {
        let mut ports = Box::new([false; 65536]);
        for rule in rules {
            if !rule.protocol.eq_ignore_ascii_case("tcp")
                && !rule.protocol.eq_ignore_ascii_case("any")
            {
                continue;
            }
            for tok in rule.local_port.split(',') {
                let tok = tok.trim();
                if let Some((s, e)) = tok.split_once('-') {
                    if let (Ok(s), Ok(e)) = (s.trim().parse::<u16>(), e.trim().parse::<u16>()) {
                        if s <= e {
                            for p in s..=e {
                                ports[p as usize] = true;
                            }
                        }
                    }
                } else if let Ok(p) = tok.parse::<u16>() {
                    ports[p as usize] = true;
                }
            }
        }
        Self { ports }
    }

    pub fn is_open(&self, port: u16) -> bool {
        self.ports[port as usize]
    }
}

const FIREWALL_LIST_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
try {
    $filters = @{}
    Get-NetFirewallPortFilter | ForEach-Object { $filters[$_.InstanceID] = $_ }
    Get-NetFirewallRule -Direction Inbound -Enabled True -Action Allow | ForEach-Object {
        $f = $filters[$_.InstanceID]
        if ($f) { "$($_.Name)|$($f.Protocol)|$($f.LocalPort -join ',')" }
    }
} catch {
    Write-Error $_
    exit 1
}
"#;

pub fn parse_firewall_rules(raw: &str) -> Vec<FirewallRuleEntry> {
    raw.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '|');
            let name = parts.next()?.trim().to_string();
            let protocol = parts.next()?.trim().to_string();
            let local_port = parts.next()?.trim().to_string();
            Some(FirewallRuleEntry {
                name,
                protocol,
                local_port,
            })
        })
        .collect()
}

pub fn gather_firewall_rules() -> (Vec<FirewallRuleEntry>, Option<String>, String) {
    let (out, detail) = exec_debug(&[
        "powershell",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        FIREWALL_LIST_SCRIPT,
    ]);
    match out {
        Some(out) => {
            let rules = parse_firewall_rules(&out);
            let log = format!("[firewall] {} -> {} rules", detail, rules.len());
            (rules, None, log)
        }
        None => {
            let log = format!("[firewall] failed: {detail}");
            let err = format!(
                "Get-NetFirewallRule failed — could not read firewall rules ({detail})"
            );
            (Vec::new(), Some(err), log)
        }
    }
}

fn validate_rule_name(name: &str) -> Result<(), String> {
    if !name.starts_with(FIREWALL_PREFIX)
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!("Invalid firewall rule name '{name}'"));
    }
    Ok(())
}

fn validate_port_spec_arg(spec: &str) -> Result<(), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty()
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c == '-')
    {
        return Err(format!("Invalid firewall port spec '{spec}'"));
    }
    let _ = parse_port_spec(trimmed)?;
    Ok(())
}

pub fn run_firewall_script(script: &str) -> Result<(), String> {
    match exec_debug(&[
        "powershell",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        script,
    ]) {
        (Some(_), _) => Ok(()),
        (None, detail) => Err(detail),
    }
}

pub fn add_firewall_range_rule(name: &str, port_spec: &str) -> Result<(), String> {
    validate_rule_name(name)?;
    validate_port_spec_arg(port_spec)?;
    let compact = format_compact_port_spec(&parse_port_spec(port_spec)?);
    let ps_ports = compact
        .split(',')
        .map(|s| format!("'{s}'"))
        .collect::<Vec<_>>()
        .join(",");
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
try {{
    Remove-NetFirewallRule -Name '{name}' -ErrorAction SilentlyContinue | Out-Null
    New-NetFirewallRule -Name '{name}' -DisplayName '{name}' -Direction Inbound -Action Allow -Protocol TCP -LocalPort @({ps_ports}) -Profile Any | Out-Null
}} catch {{
    Write-Error $_
    exit 1
}}
"#
    );
    run_firewall_script(&script)
}

pub fn remove_firewall_rule_by_name(name: &str) -> Result<(), String> {
    validate_rule_name(name)?;
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
try {{
    if (Get-NetFirewallRule -Name '{name}' -ErrorAction SilentlyContinue) {{
        Remove-NetFirewallRule -Name '{name}'
    }}
}} catch {{
    Write-Error $_
    exit 1
}}
"#
    );
    run_firewall_script(&script)
}

pub fn plan_firewall_diff(
    rules: &[FirewallRuleEntry],
    remove_ports: &HashSet<u16>,
) -> Vec<FirewallMutation> {
    let mut mutations = Vec::new();
    for rule in rules {
        if !rule.name.starts_with(FIREWALL_PREFIX)
            || rule.name.starts_with(POLICY_FIREWALL_PREFIX)
        {
            continue;
        }
        let Ok(existing) = parse_port_spec(&rule.local_port) else {
            continue;
        };
        if !existing.iter().any(|p| remove_ports.contains(p)) {
            continue;
        }
        let remaining = subtract_port_sets(&existing, remove_ports);
        if remaining.is_empty() {
            mutations.push(FirewallMutation::Delete {
                name: rule.name.clone(),
            });
        } else {
            mutations.push(FirewallMutation::Update {
                name: rule.name.clone(),
                new_port_spec: format_compact_port_spec(&remaining),
            });
        }
    }
    mutations
}

pub fn close_firewall_ports(ports_to_remove: &[u16]) -> Result<(), String> {
    if ports_to_remove.is_empty() {
        return Ok(());
    }
    let (rules, err, _) = gather_firewall_rules();
    if let Some(e) = err {
        return Err(e);
    }
    let remove_set: HashSet<u16> = ports_to_remove.iter().copied().collect();
    let mutations = plan_firewall_diff(&rules, &remove_set);
    if mutations.is_empty() {
        return Ok(());
    }

    let mut body = String::from("$ErrorActionPreference = 'Stop'\ntry {\n");
    for m in mutations {
        match m {
            FirewallMutation::Delete { name } => {
                validate_rule_name(&name)?;
                body.push_str(&format!(
                    "    Remove-NetFirewallRule -Name '{name}' -ErrorAction SilentlyContinue | Out-Null\n"
                ));
            }
            FirewallMutation::Update {
                name,
                new_port_spec,
            } => {
                validate_rule_name(&name)?;
                validate_port_spec_arg(&new_port_spec)?;
                let ps_ports = new_port_spec
                    .split(',')
                    .map(|s| format!("'{s}'"))
                    .collect::<Vec<_>>()
                    .join(",");
                body.push_str(&format!(
                    "    Set-NetFirewallRule -Name '{name}' -LocalPort @({ps_ports}) | Out-Null\n"
                ));
            }
        }
    }
    body.push_str("} catch {\n    Write-Error $_\n    exit 1\n}\n");
    run_firewall_script(&body)
}

pub fn open_firewall_ports(ports: &[u16]) -> Result<(), String> {
    if ports.is_empty() {
        return Ok(());
    }
    let compact = format_compact_port_spec(ports);
    let name = if ports.len() == 1 {
        format!("{FIREWALL_PREFIX}{}", ports[0])
    } else {
        let min_p = ports.iter().copied().min().unwrap_or(0);
        let max_p = ports.iter().copied().max().unwrap_or(0);
        format!("{FIREWALL_PREFIX}{min_p}-{max_p}")
    };
    add_firewall_range_rule(&name, &compact)
}

pub fn sync_policy_firewall_rules_with_existing(
    existing_rules: &[FirewallRuleEntry],
    desired_lan_policies: &[(String, String)],
) -> Result<bool, String> {
    let mut existing_policy_map: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for r in existing_rules {
        if r.name.starts_with(POLICY_FIREWALL_PREFIX) {
            existing_policy_map.insert(r.name.clone(), r.local_port.clone());
        }
    }

    let mut desired_map: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for (id, port_spec) in desired_lan_policies {
        let rule_name = format!("{POLICY_FIREWALL_PREFIX}{id}");
        validate_rule_name(&rule_name)?;
        if let Ok(ports) = parse_port_spec(port_spec) {
            if !ports.is_empty() {
                desired_map.insert(rule_name, format_compact_port_spec(&ports));
            }
        }
    }

    let mut ops = Vec::new();
    for old_name in existing_policy_map.keys() {
        if !desired_map.contains_key(old_name) {
            ops.push(format!(
                "    Remove-NetFirewallRule -Name '{old_name}' -ErrorAction SilentlyContinue | Out-Null"
            ));
        }
    }
    for (name, compact) in &desired_map {
        let same = existing_policy_map
            .get(name)
            .and_then(|old_spec| parse_port_spec(old_spec).ok())
            .map(|old_ports| format_compact_port_spec(&old_ports) == *compact)
            .unwrap_or(false);
        if !same {
            let ps_ports = compact
                .split(',')
                .map(|s| format!("'{s}'"))
                .collect::<Vec<_>>()
                .join(",");
            ops.push(format!(
                "    Remove-NetFirewallRule -Name '{name}' -ErrorAction SilentlyContinue | Out-Null"
            ));
            ops.push(format!(
                "    New-NetFirewallRule -Name '{name}' -DisplayName '{name}' -Direction Inbound -Action Allow -Protocol TCP -LocalPort @({ps_ports}) -Profile Any | Out-Null"
            ));
        }
    }

    if ops.is_empty() {
        return Ok(false);
    }

    let mut script = String::from("$ErrorActionPreference = 'Stop'\ntry {\n");
    for line in ops {
        script.push_str(&line);
        script.push('\n');
    }
    script.push_str("} catch {\n    Write-Error $_\n    exit 1\n}\n");
    run_firewall_script(&script)?;
    Ok(true)
}

pub fn sync_policy_firewall_rules(desired_lan_policies: &[(String, String)]) -> Result<(), String> {
    let (existing_rules, err, _) = gather_firewall_rules();
    if let Some(e) = err {
        return Err(e);
    }
    sync_policy_firewall_rules_with_existing(&existing_rules, desired_lan_policies)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_ignores_any_and_matches_ranges() {
        let rules = vec![
            FirewallRuleEntry {
                name: "System-Any".into(),
                protocol: "TCP".into(),
                local_port: "Any".into(),
            },
            FirewallRuleEntry {
                name: "WSLForward-5000-5002".into(),
                protocol: "TCP".into(),
                local_port: "5000-5002,8080".into(),
            },
        ];
        let bm = FirewallBitmap::from_rules(&rules);
        assert!(!bm.is_open(80));
        assert!(bm.is_open(5000));
        assert!(bm.is_open(5001));
        assert!(bm.is_open(5002));
        assert!(bm.is_open(8080));
        assert!(!bm.is_open(5003));
    }

    #[test]
    fn plans_range_split_and_ignores_external_rules() {
        let rules = vec![
            FirewallRuleEntry {
                name: "WSLForward-5000-5049".into(),
                protocol: "TCP".into(),
                local_port: "5000-5049".into(),
            },
            FirewallRuleEntry {
                name: "WSLForward-8080".into(),
                protocol: "TCP".into(),
                local_port: "8080".into(),
            },
            FirewallRuleEntry {
                name: "UserCustomRule".into(),
                protocol: "TCP".into(),
                local_port: "5015".into(),
            },
        ];
        let remove: HashSet<u16> = [5015, 8080].into_iter().collect();
        let diff = plan_firewall_diff(&rules, &remove);
        assert_eq!(
            diff,
            vec![
                FirewallMutation::Update {
                    name: "WSLForward-5000-5049".into(),
                    new_port_spec: "5000-5014,5016-5049".into(),
                },
                FirewallMutation::Delete {
                    name: "WSLForward-8080".into(),
                },
            ]
        );
    }
}
