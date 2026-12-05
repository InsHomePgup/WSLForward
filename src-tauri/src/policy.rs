use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::port_spec::parse_port_spec;
use crate::wsl_watcher::WslBindScope;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ServiceVisibility {
    Stopped,
    Local,
    Lan,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PolicyMatchType {
    PortRange,
    Process,
    DockerProject,
    Distro,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleSource {
    Manual,
    Auto,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleTransport {
    Netsh,
    LoopbackBridge,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AutoForwardPolicy {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub match_type: PolicyMatchType,
    pub ports: String,
    pub process_patterns: Vec<String>,
    pub docker_projects: Vec<String>,
    pub distros: Vec<String>,
    pub exclude_ports: Vec<u16>,
    pub visibility: ServiceVisibility,
    pub include_loopback: bool,
    pub grace_period_secs: u64,
    pub auto_avoid_conflict: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PinnedService {
    pub id: String,
    pub distro: String,
    pub connect_port: u16,
    pub preferred_listen_port: u16,
    pub alias: String,
    pub service_name: String,
    pub visibility: ServiceVisibility,
    pub auto_avoid_conflict: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PinnedRule {
    pub listen_addr: String,
    pub listen_port: u16,
    pub connect_port: u16,
    pub allow_lan: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ManagedRuleRecord {
    pub listen_addr: String,
    pub listen_port: u16,
    pub connect_addr: String,
    pub connect_port: u16,
    pub distro: String,
    pub policy_id: String,
    pub transport: RuleTransport,
    pub wsl_bind: WslBindScope,
    pub avoided_from: Option<u16>,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CloseBehavior {
    #[default]
    DirectExit,
    MinimizeToTray,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub auto_forward_paused: bool,
    pub emergency_stop: bool,
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub close_behavior: CloseBehavior,
    #[serde(default = "default_true")]
    pub show_tray_icon: bool,
    #[serde(default)]
    pub launch_at_login_background: bool,
    pub cleanup_auto_on_exit: bool,
    #[serde(default = "default_true")]
    pub auto_cleanup_idle_rules: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            auto_forward_paused: false,
            emergency_stop: false,
            minimize_to_tray: false,
            close_behavior: CloseBehavior::DirectExit,
            show_tray_icon: true,
            launch_at_login_background: false,
            cleanup_auto_on_exit: false,
            auto_cleanup_idle_rules: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct PolicyFileData {
    pub policies: Vec<AutoForwardPolicy>,
    pub pinned: Vec<PinnedService>,
    #[serde(default)]
    pub pinned_rules: Vec<PinnedRule>,
    pub settings: AppSettings,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ManagedFileData {
    pub rules: Vec<ManagedRuleRecord>,
}

pub struct PolicyStore {
    policies_path: PathBuf,
    managed_path: PathBuf,
    pub data: PolicyFileData,
    pub managed: ManagedFileData,
}

fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create_dir_all failed: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| format!("write temp file failed: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename temp file failed: {e}"))?;
    Ok(())
}

impl PolicyStore {
    pub fn load(app_data_dir: &Path) -> Self {
        let policies_path = app_data_dir.join("policies.json");
        let managed_path = app_data_dir.join("managed.json");

        let data = fs::read_to_string(&policies_path)
            .ok()
            .and_then(|s| serde_json::from_str::<PolicyFileData>(&s).ok())
            .unwrap_or_default();

        let managed = fs::read_to_string(&managed_path)
            .ok()
            .and_then(|s| serde_json::from_str::<ManagedFileData>(&s).ok())
            .unwrap_or_default();

        Self {
            policies_path,
            managed_path,
            data,
            managed,
        }
    }

    pub fn save_policies(&self) -> Result<(), String> {
        atomic_write_json(&self.policies_path, &self.data)
    }

    pub fn save_managed(&self) -> Result<(), String> {
        atomic_write_json(&self.managed_path, &self.managed)
    }
}

pub fn policy_matches_service(
    policy: &AutoForwardPolicy,
    service_port: u16,
    bind_scope: WslBindScope,
    distro: &str,
    process_name: Option<&str>,
    framework: Option<&str>,
    docker_projects: &[&str],
) -> bool {
    if !policy.enabled || policy.visibility == ServiceVisibility::Stopped {
        return false;
    }
    if bind_scope == WslBindScope::Loopback && !policy.include_loopback {
        return false;
    }
    if policy.exclude_ports.contains(&service_port) {
        return false;
    }
    match policy.match_type {
        PolicyMatchType::PortRange => {
            let Ok(ports) = parse_port_spec(&policy.ports) else {
                return false;
            };
            ports.contains(&service_port)
        }
        PolicyMatchType::Process => {
            let hay = format!(
                "{} {}",
                process_name.unwrap_or_default().to_lowercase(),
                framework.unwrap_or_default().to_lowercase()
            );
            if hay.trim().is_empty() {
                return false;
            }
            policy
                .process_patterns
                .iter()
                .map(|p| p.trim().to_lowercase())
                .filter(|p| !p.is_empty())
                .any(|pat| hay.contains(&pat))
        }
        PolicyMatchType::DockerProject => {
            let wanted: HashSet<String> = policy
                .docker_projects
                .iter()
                .map(|p| p.trim().to_lowercase())
                .filter(|p| !p.is_empty())
                .collect();
            docker_projects
                .iter()
                .any(|proj| wanted.contains(&proj.to_lowercase()))
        }
        PolicyMatchType::Distro => {
            let d_lower = distro.to_lowercase();
            policy
                .distros
                .iter()
                .map(|d| d.trim().to_lowercase())
                .filter(|d| !d.is_empty())
                .any(|d| d == d_lower)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_policy(match_type: PolicyMatchType) -> AutoForwardPolicy {
        AutoForwardPolicy {
            id: "p1".into(),
            name: "dev".into(),
            enabled: true,
            match_type,
            ports: "5000-5100".into(),
            process_patterns: vec!["node".into(), "vite".into()],
            docker_projects: vec!["shop-app".into()],
            distros: vec!["Ubuntu".into()],
            exclude_ports: vec![5005],
            visibility: ServiceVisibility::Lan,
            include_loopback: true,
            grace_period_secs: 15,
            auto_avoid_conflict: true,
        }
    }

    #[test]
    fn matches_all_policy_types_and_exclusions() {
        let p_range = sample_policy(PolicyMatchType::PortRange);
        assert!(policy_matches_service(&p_range, 5000, WslBindScope::Any, "Ubuntu", None, None, &[]));
        assert!(!policy_matches_service(&p_range, 5005, WslBindScope::Any, "Ubuntu", None, None, &[]));
        assert!(!policy_matches_service(&p_range, 4999, WslBindScope::Any, "Ubuntu", None, None, &[]));

        let mut p_proc = sample_policy(PolicyMatchType::Process);
        p_proc.include_loopback = false;
        assert!(policy_matches_service(&p_proc, 3000, WslBindScope::Any, "Ubuntu", Some("node"), None, &[]));
        assert!(policy_matches_service(&p_proc, 5173, WslBindScope::Any, "Ubuntu", Some("node"), Some("vite"), &[]));
        assert!(!policy_matches_service(&p_proc, 3000, WslBindScope::Loopback, "Ubuntu", Some("node"), None, &[]));

        let p_docker = sample_policy(PolicyMatchType::DockerProject);
        assert!(policy_matches_service(&p_docker, 8080, WslBindScope::Any, "Ubuntu", None, None, &["shop-app"]));
        assert!(!policy_matches_service(&p_docker, 8080, WslBindScope::Any, "Ubuntu", None, None, &["other"]));

        let p_distro = sample_policy(PolicyMatchType::Distro);
        assert!(policy_matches_service(&p_distro, 9000, WslBindScope::Any, "ubuntu", None, None, &[]));
    }
}
