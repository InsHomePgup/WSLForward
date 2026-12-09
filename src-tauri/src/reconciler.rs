use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex, RwLock};

use crate::docker::{gather_docker_containers, DockerContainer};
use crate::firewall::{
    close_firewall_ports, gather_firewall_rules, open_firewall_ports, sync_policy_firewall_rules,
    sync_policy_firewall_rules_with_existing, FirewallBitmap, FirewallRuleEntry,
};
use crate::loopback_bridge::{ActiveBridgeInfo, LoopbackBridgeManager};
use crate::netsh::{self, show_all_rules, BatchSummary};
use crate::policy::{
    policy_matches_service, AppSettings, AutoForwardPolicy, ManagedRuleRecord, PinnedService,
    PolicyMatchType, PolicyStore, RuleSource, RuleTransport, ServiceVisibility,
};
use crate::port_spec::{format_compact_port_spec, parse_port_spec, subtract_port_sets};
use crate::win_net::{
    can_terminate_process, collect_win_net_snapshot, stop_windows_service,
    terminate_windows_process, WinNetSnapshot, WinPortOwnerKind, WinPortState, WinProcessInfo,
    WinServiceInfo,
};
use crate::wsl_watcher::{
    classify_service_category, scan_running_distros, ServiceCategory, WatcherStatus,
    WslBindScope, WslDistroInfo, WslScanResult,
};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DockerMatch {
    pub name: String,
    pub host_port: u16,
    pub container_port: Option<u16>,
    pub proto: String,
    pub compose_project: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PortProxyRule {
    pub listen_addr: String,
    pub listen_port: String,
    pub connect_addr: String,
    pub connect_port: String,
    pub win_open: bool,
    pub firewall_open: bool,
    pub wsl_running: bool,
    pub docker_matches: Vec<DockerMatch>,
    pub source: RuleSource,
    pub policy_id: Option<String>,
    pub transport: RuleTransport,
    pub wsl_bind: String,
    pub win_state: String,
    pub conflict_pid: Option<u32>,
    pub conflict_process: Option<String>,
    pub in_excluded_range: bool,
    pub avoided_from: Option<u16>,
    pub avoided_by_pid: Option<u32>,
    pub avoided_by_process: Option<String>,
    pub avoided_reason: Option<String>,
    pub pending_remove_in_secs: Option<u64>,
    pub pinned: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ServiceVisibilityItem {
    pub distro: String,
    pub connect_port: u16,
    pub alias: Option<String>,
    pub service_name: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct UpdateRulePayload {
    pub old_listen_addr: String,
    pub old_listen_port: u16,
    pub old_transport: RuleTransport,
    pub new_listen_addr: String,
    pub new_listen_port: u16,
    pub new_connect_addr: String,
    pub new_connect_port: u16,
    pub allow_lan: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DiscoveredService {
    pub id: String,
    pub distro: String,
    pub service_name: String,
    pub alias: Option<String>,
    pub process_name: Option<String>,
    pub framework: Option<String>,
    pub category: ServiceCategory,
    pub project_dir: Option<String>,
    pub docker_container: Option<String>,
    pub docker_project: Option<String>,
    pub connect_addr: String,
    pub connect_port: u16,
    pub listen_addr: String,
    pub listen_port: Option<u16>,
    pub wsl_bind: String,
    pub wsl_live: bool,
    pub visibility: ServiceVisibility,
    pub source: RuleSource,
    pub policy_id: Option<String>,
    pub policy_name: Option<String>,
    pub transport: Option<RuleTransport>,
    pub win_state: String,
    pub conflict_pid: Option<u32>,
    pub conflict_process: Option<String>,
    pub in_excluded_range: bool,
    pub avoided_from: Option<u16>,
    pub avoided_by_pid: Option<u32>,
    pub avoided_by_process: Option<String>,
    pub avoided_reason: Option<String>,
    pub pinned: bool,
    pub pinned_id: Option<String>,
    pub pending_remove_in_secs: Option<u64>,
    pub localhost_forwarded: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WinOccupiedPort {
    pub id: String,
    pub port: u16,
    pub listen_addrs: Vec<String>,
    pub has_ipv4: bool,
    pub has_ipv6: bool,
    pub pid: u32,
    pub process_name: String,
    pub exe_path: Option<String>,
    pub services: Vec<WinServiceInfo>,
    pub owner_kind: WinPortOwnerKind,
    pub conflicts_with_wsl: bool,
    pub conflict_wsl_services: Vec<String>,
    pub is_avoided_port: bool,
    pub can_terminate: bool,
    pub can_stop_service: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct HubSnapshot {
    pub services: Vec<DiscoveredService>,
    pub rules: Vec<PortProxyRule>,
    pub policies: Vec<AutoForwardPolicy>,
    pub pinned: Vec<PinnedService>,
    pub distros: Vec<WslDistroInfo>,
    pub docker_containers: Vec<DockerContainer>,
    pub settings: AppSettings,
    pub watcher_status: WatcherStatus,
    pub lan_ips: Vec<String>,
    pub excluded_ranges: Vec<(u16, u16)>,
    pub wsl_ports: Vec<u16>,
    pub win_ports: Vec<WinOccupiedPort>,
    pub errors: Vec<String>,
    pub debug_log: Vec<String>,
}

#[derive(Clone, Debug)]
struct ConflictRecord {
    pid: Option<u32>,
    excluded: bool,
}

pub struct AppState {
    pub policy_store: RwLock<PolicyStore>,
    pub bridge: LoopbackBridgeManager,
    pending_removals: Mutex<HashMap<String, (Instant, u64)>>,
    conflicts: Mutex<HashMap<String, ConflictRecord>>,
    cached_wsl: RwLock<WslScanResult>,
    cached_docker: RwLock<Vec<DockerContainer>>,
    pub cached_win_net: RwLock<WinNetSnapshot>,
    pub cached_netsh: RwLock<Vec<(String, String, String, String)>>,
    pub cached_fw: RwLock<Vec<FirewallRuleEntry>>,
    cached_errors: RwLock<Vec<String>>,
    cached_debug_log: RwLock<Vec<String>>,
    last_policy_fw_sig: Mutex<Option<String>>,
    pub watcher_paused: Arc<AtomicBool>,
    pub quitting: Arc<AtomicBool>,
    fast_loaded: AtomicBool,
    slow_refresh_in_flight: AtomicBool,
    reconcile_lock: Mutex<()>,
}

fn managed_key(distro: &str, port: u16) -> String {
    format!("{}::{port}", distro.to_lowercase())
}

fn idle_key(listen_addr: &str, listen_port: u16) -> String {
    format!("idle::{listen_addr}:{listen_port}")
}

fn pin_policy_id(pin_id: &str) -> String {
    format!("pin:{pin_id}")
}

fn format_win_state(state: &WinPortState) -> (&'static str, Option<u32>) {
    match state {
        WinPortState::Listening => ("listening", None),
        WinPortState::PortConflict { pid } => ("port_conflict", Some(*pid)),
        WinPortState::Closed => ("closed", None),
    }
}

fn should_reuse_managed_port(
    prev_listen: u16,
    prev_avoided_from: Option<u16>,
    preferred_listen: u16,
) -> bool {
    prev_listen == preferred_listen || prev_avoided_from == Some(preferred_listen)
}

pub fn is_preferred_port_free(
    win_snap: &WinNetSnapshot,
    port: u16,
    reserved: &HashSet<u16>,
) -> bool {
    port > 0
        && !reserved.contains(&port)
        && !win_snap.is_in_excluded_range(port)
        && win_snap.is_port_occupied_by_other(port).is_none()
}

pub fn compute_avoided_reason(win_snap: &WinNetSnapshot, orig_port: u16) -> String {
    if win_snap.is_in_excluded_range(orig_port) {
        "excluded_range".to_string()
    } else if win_snap.is_port_occupied_by_other(orig_port).is_some() {
        "occupied".to_string()
    } else {
        "reserved_by_rule".to_string()
    }
}

fn validate_listen_addr(addr: &str) -> Result<String, String> {
    let trimmed = addr.trim();
    if trimmed == "*" {
        return Ok("*".to_string());
    }
    trimmed
        .parse::<Ipv4Addr>()
        .map(|ip| ip.to_string())
        .map_err(|_| format!("Invalid IPv4 address '{addr}'"))
}

fn validate_ipv4_addr(addr: &str) -> Result<String, String> {
    addr.trim()
        .parse::<Ipv4Addr>()
        .map(|ip| ip.to_string())
        .map_err(|_| format!("Invalid IPv4 address '{addr}'"))
}

fn is_port_in_use_elsewhere(
    port: u16,
    ignore_netsh: Option<(&str, u16)>,
    netsh_rows: &[(String, String, String, String)],
    bridges: &[ActiveBridgeInfo],
) -> bool {
    let used_by_netsh = netsh_rows.iter().any(|(la, lp, _, _)| {
        let Ok(lp_u16) = lp.parse::<u16>() else {
            return false;
        };
        if lp_u16 != port {
            return false;
        }
        ignore_netsh != Some((la.as_str(), lp_u16))
    });
    let used_by_bridge = bridges.iter().any(|b| b.listen_port == port);
    used_by_netsh || used_by_bridge
}

fn check_port_availability(
    target_addr: &str,
    target_port: u16,
    ignore_netsh: Option<(&str, u16)>,
    ignore_bridge_port: Option<u16>,
    check_win_occupied: bool,
    netsh_rows: &[(String, String, String, String)],
    active_bridges: &[ActiveBridgeInfo],
    win_snap: &WinNetSnapshot,
) -> Result<(), String> {
    if target_port == 0 {
        return Err("Ports must be between 1 and 65535".to_string());
    }
    for (la, lp, _, _) in netsh_rows {
        let Ok(lp_u16) = lp.parse::<u16>() else {
            continue;
        };
        if lp_u16 != target_port {
            continue;
        }
        if ignore_netsh == Some((la.as_str(), lp_u16)) {
            continue;
        }
        let overlaps = la == target_addr
            || la == "*"
            || la == "0.0.0.0"
            || target_addr == "*"
            || target_addr == "0.0.0.0"
            || target_addr == "LAN";
        if overlaps {
            return Err(format!(
                "Port {target_port} is already used by another forwarding rule"
            ));
        }
    }
    for b in active_bridges {
        if b.listen_port == target_port && ignore_bridge_port != Some(b.listen_port) {
            return Err(format!(
                "Port {target_port} is already used by another forwarding rule"
            ));
        }
    }
    if check_win_occupied {
        if win_snap.is_in_excluded_range(target_port) {
            return Err(format!(
                "Port {target_port} is in Windows reserved port range"
            ));
        }
        if let Some(pid) = win_snap.is_port_occupied_by_other(target_port) {
            if let Some(label) = win_snap.process_display_label(pid) {
                return Err(format!(
                    "Port {target_port} is occupied by {label} (PID {pid})"
                ));
            }
            return Err(format!("Port {target_port} is occupied by PID {pid}"));
        }
    }
    Ok(())
}

impl AppState {
    pub fn new(app_data_dir: PathBuf) -> Self {
        let store = PolicyStore::load(&app_data_dir);
        let paused = store.data.settings.auto_forward_paused || store.data.settings.emergency_stop;
        Self {
            policy_store: RwLock::new(store),
            bridge: LoopbackBridgeManager::new(),
            pending_removals: Mutex::new(HashMap::new()),
            conflicts: Mutex::new(HashMap::new()),
            cached_wsl: RwLock::new(WslScanResult::default()),
            cached_docker: RwLock::new(Vec::new()),
            cached_win_net: RwLock::new(WinNetSnapshot::default()),
            cached_netsh: RwLock::new(Vec::new()),
            cached_fw: RwLock::new(Vec::new()),
            cached_errors: RwLock::new(Vec::new()),
            cached_debug_log: RwLock::new(Vec::new()),
            last_policy_fw_sig: Mutex::new(None),
            watcher_paused: Arc::new(AtomicBool::new(paused)),
            quitting: Arc::new(AtomicBool::new(false)),
            fast_loaded: AtomicBool::new(false),
            slow_refresh_in_flight: AtomicBool::new(false),
            reconcile_lock: Mutex::new(()),
        }
    }

    pub async fn refresh_fast_sources(&self) {
        let start = Instant::now();
        let netsh_task = tokio::task::spawn_blocking(show_all_rules);
        let fw_task = tokio::task::spawn_blocking(gather_firewall_rules);
        let win_task = tokio::task::spawn_blocking(collect_win_net_snapshot);

        let mut errors = Vec::new();
        let mut debug_log = Vec::new();

        let netsh_rows = match netsh_task.await {
            Ok((rows, err_opt, log)) => {
                debug_log.push(log);
                if let Some(e) = err_opt {
                    errors.push(e);
                }
                rows
            }
            Err(e) => {
                errors.push(format!("netsh task failed: {e}"));
                Vec::new()
            }
        };

        let fw_rules = match fw_task.await {
            Ok((rules, err_opt, log)) => {
                if !log.is_empty() {
                    debug_log.push(log);
                }
                if let Some(e) = err_opt {
                    errors.push(e);
                }
                rules
            }
            Err(e) => {
                errors.push(format!("Firewall scan task failed: {e}"));
                Vec::new()
            }
        };

        let win_snap = match win_task.await {
            Ok(snap) => {
                debug_log.push(format!(
                    "[win_net] {} listeners, {} LAN IPs, {} excluded ranges",
                    snap.listeners.len(),
                    snap.lan_ips.len(),
                    snap.excluded_ranges.len()
                ));
                snap
            }
            Err(e) => {
                errors.push(format!("Windows network scan failed: {e}"));
                WinNetSnapshot::default()
            }
        };

        debug_log.push(format!("[refresh_fast] {:?}", start.elapsed()));

        *self.cached_netsh.write().await = netsh_rows;
        *self.cached_fw.write().await = fw_rules;
        *self.cached_win_net.write().await = win_snap;
        *self.cached_errors.write().await = errors;
        *self.cached_debug_log.write().await = debug_log;
        self.fast_loaded.store(true, Ordering::SeqCst);
    }

    pub async fn ensure_fast_snapshot_and_kick_slow(self: &Arc<Self>, app: &AppHandle) {
        if !self.fast_loaded.load(Ordering::SeqCst) {
            let _lock = self.reconcile_lock.lock().await;
            if !self.fast_loaded.load(Ordering::SeqCst) {
                self.refresh_fast_sources().await;
            }
        }
        self.kick_slow_refresh(app);
    }

    pub fn kick_slow_refresh(self: &Arc<Self>, app: &AppHandle) {
        if self
            .slow_refresh_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let st = Arc::clone(self);
        let app_c = app.clone();
        tauri::async_runtime::spawn(async move {
            let start = Instant::now();
            let wsl_task = tokio::task::spawn_blocking(scan_running_distros);
            let docker_task = tokio::task::spawn_blocking(gather_docker_containers);

            if let Ok(scan) = wsl_task.await {
                let logs = scan.logs.clone();
                *st.cached_wsl.write().await = scan;
                st.cached_debug_log.write().await.extend(logs);
                st.reconcile(&app_c, false).await;
            }

            if let Ok((containers, logs)) = docker_task.await {
                let changed = *st.cached_docker.read().await != containers;
                *st.cached_docker.write().await = containers;
                st.cached_debug_log.write().await.extend(logs);
                st.cached_debug_log
                    .write()
                    .await
                    .push(format!("[refresh_slow] {:?}", start.elapsed()));
                if changed {
                    st.reconcile(&app_c, false).await;
                }
            }

            st.slow_refresh_in_flight.store(false, Ordering::SeqCst);
        });
    }

    pub async fn refresh_sources(&self) {
        let start = Instant::now();
        let netsh_task = tokio::task::spawn_blocking(show_all_rules);
        let wsl_task = tokio::task::spawn_blocking(scan_running_distros);
        let docker_task = tokio::task::spawn_blocking(gather_docker_containers);
        let fw_task = tokio::task::spawn_blocking(gather_firewall_rules);
        let win_task = tokio::task::spawn_blocking(collect_win_net_snapshot);

        let mut errors = Vec::new();
        let mut debug_log = Vec::new();

        let netsh_rows = match netsh_task.await {
            Ok((rows, err_opt, log)) => {
                debug_log.push(log);
                if let Some(e) = err_opt {
                    errors.push(e);
                }
                rows
            }
            Err(e) => {
                errors.push(format!("netsh task failed: {e}"));
                Vec::new()
            }
        };

        let wsl_scan = match wsl_task.await {
            Ok(scan) => {
                debug_log.extend(scan.logs.clone());
                scan
            }
            Err(e) => {
                errors.push(format!("WSL scan task failed: {e}"));
                WslScanResult::default()
            }
        };

        let containers = match docker_task.await {
            Ok((c, logs)) => {
                debug_log.extend(logs);
                c
            }
            Err(e) => {
                errors.push(format!("Docker scan task failed: {e}"));
                Vec::new()
            }
        };

        let fw_rules = match fw_task.await {
            Ok((rules, err_opt, log)) => {
                if !log.is_empty() {
                    debug_log.push(log);
                }
                if let Some(e) = err_opt {
                    errors.push(e);
                }
                rules
            }
            Err(e) => {
                errors.push(format!("Firewall scan task failed: {e}"));
                Vec::new()
            }
        };

        let win_snap = match win_task.await {
            Ok(snap) => {
                debug_log.push(format!(
                    "[win_net] {} listeners, {} LAN IPs, {} excluded ranges",
                    snap.listeners.len(),
                    snap.lan_ips.len(),
                    snap.excluded_ranges.len()
                ));
                snap
            }
            Err(e) => {
                errors.push(format!("Windows network scan failed: {e}"));
                WinNetSnapshot::default()
            }
        };

        debug_log.push(format!("[refresh_sources] {:?}", start.elapsed()));

        *self.cached_netsh.write().await = netsh_rows;
        *self.cached_wsl.write().await = wsl_scan;
        *self.cached_docker.write().await = containers;
        *self.cached_fw.write().await = fw_rules;
        *self.cached_win_net.write().await = win_snap;
        *self.cached_errors.write().await = errors;
        *self.cached_debug_log.write().await = debug_log;
        self.fast_loaded.store(true, Ordering::SeqCst);
    }

    pub async fn reconcile(&self, app: &AppHandle, refresh_first: bool) {
        let _lock = self.reconcile_lock.lock().await;
        if refresh_first {
            self.refresh_sources().await;
        }

        let (policies, pinned, pinned_rules, settings, existing_managed) = {
            let guard = self.policy_store.read().await;
            (
                guard.data.policies.clone(),
                guard.data.pinned.clone(),
                guard.data.pinned_rules.clone(),
                guard.data.settings.clone(),
                guard.managed.rules.clone(),
            )
        };
        let pinned_rule_keys: HashSet<(String, u16)> = pinned_rules
            .iter()
            .map(|r| (r.listen_addr.clone(), r.listen_port))
            .collect();

        self.watcher_paused.store(
            settings.auto_forward_paused || settings.emergency_stop,
            Ordering::SeqCst,
        );

        let wsl_scan = self.cached_wsl.read().await.clone();
        let containers = self.cached_docker.read().await.clone();
        let win_snap = self.cached_win_net.read().await.clone();
        let netsh_rows = self.cached_netsh.read().await.clone();

        if settings.emergency_stop {
            self.bridge.stop_all().await;
            let netsh_targets: Vec<(String, u16)> = existing_managed
                .iter()
                .filter(|m| m.transport == RuleTransport::Netsh)
                .map(|m| (m.listen_addr.clone(), m.listen_port))
                .collect();
            if !netsh_targets.is_empty() {
                let _ = netsh::delete_rules_batch(&netsh_targets).await;
            }
            self.sync_policy_fw_cached(&[]).await;
            self.pending_removals.lock().await.clear();
            self.conflicts.lock().await.clear();
            {
                let mut guard = self.policy_store.write().await;
                guard.managed.rules.clear();
                let _ = guard.save_managed();
            }
            self.refresh_sources().await;
            let _ = app.emit("services-updated", ());
            return;
        }

        let existing_managed_keys: HashSet<(String, u16)> = existing_managed
            .iter()
            .filter(|m| m.transport == RuleTransport::Netsh)
            .map(|m| (m.listen_addr.clone(), m.listen_port))
            .collect();

        let manual_netsh_ports: HashSet<(String, u16)> = netsh_rows
            .iter()
            .filter_map(|(la, lp, _, _)| {
                let p = lp.parse::<u16>().ok()?;
                let key = (la.clone(), p);
                if existing_managed_keys.contains(&key) {
                    None
                } else {
                    Some(key)
                }
            })
            .collect();

        let manual_connect_ports: HashSet<u16> = netsh_rows
            .iter()
            .filter_map(|(la, lp, _, cp)| {
                let lp_u16 = lp.parse::<u16>().ok()?;
                let cp_u16 = cp.parse::<u16>().ok()?;
                if existing_managed_keys.contains(&(la.clone(), lp_u16)) {
                    None
                } else {
                    Some(cp_u16)
                }
            })
            .collect();

        let mut reserved_listen_ports: HashSet<u16> =
            manual_netsh_ports.iter().map(|(_, p)| *p).collect();

        let existing_managed_map: HashMap<String, ManagedRuleRecord> = existing_managed
            .iter()
            .map(|m| (managed_key(&m.distro, m.connect_port), m.clone()))
            .collect();

        struct DesiredAction {
            key: String,
            distro: String,
            connect_addr: String,
            connect_port: u16,
            preferred_listen: u16,
            policy_id: String,
            visibility: ServiceVisibility,
            wsl_bind: WslBindScope,
            auto_avoid: bool,
        }

        let mut desired: Vec<DesiredAction> = Vec::new();
        let mut live_keys = HashSet::new();

        for sock in &wsl_scan.sockets {
            let key = managed_key(&sock.distro, sock.port);
            live_keys.insert(key.clone());

            let docker_projects: Vec<&str> = containers
                .iter()
                .filter(|c| {
                    c.ports
                        .iter()
                        .any(|p| p.host_port == sock.port || p.container_port == Some(sock.port))
                })
                .filter_map(|c| c.compose_project.as_deref())
                .collect();

            if let Some(pin) = pinned
                .iter()
                .find(|p| p.distro.eq_ignore_ascii_case(&sock.distro) && p.connect_port == sock.port)
            {
                if pin.visibility != ServiceVisibility::Stopped {
                    desired.push(DesiredAction {
                        key,
                        distro: sock.distro.clone(),
                        connect_addr: sock.wsl_ip.clone(),
                        connect_port: sock.port,
                        preferred_listen: pin.preferred_listen_port,
                        policy_id: pin_policy_id(&pin.id),
                        visibility: pin.visibility,
                        wsl_bind: sock.bind_scope,
                        auto_avoid: pin.auto_avoid_conflict,
                    });
                }
                continue;
            }

            if settings.auto_forward_paused {
                continue;
            }

            // Pick highest-priority matching enabled policy (LAN beats Local)
            let mut matched_policy: Option<&AutoForwardPolicy> = None;
            for pol in &policies {
                if policy_matches_service(
                    pol,
                    sock.port,
                    sock.bind_scope,
                    &sock.distro,
                    sock.process_name.as_deref(),
                    sock.framework.as_deref(),
                    &docker_projects,
                ) {
                    let replace = match matched_policy {
                        None => true,
                        Some(prev) => {
                            pol.visibility == ServiceVisibility::Lan
                                && prev.visibility != ServiceVisibility::Lan
                        }
                    };
                    if replace {
                        matched_policy = Some(pol);
                    }
                }
            }

            if let Some(pol) = matched_policy {
                desired.push(DesiredAction {
                    key,
                    distro: sock.distro.clone(),
                    connect_addr: sock.wsl_ip.clone(),
                    connect_port: sock.port,
                    preferred_listen: sock.port,
                    policy_id: pol.id.clone(),
                    visibility: pol.visibility,
                    wsl_bind: sock.bind_scope,
                    auto_avoid: pol.auto_avoid_conflict,
                });
            }
        }

        // Handle pending removals for managed rules whose WSL socket vanished
        let live_wsl_ports_all: HashSet<u16> = wsl_scan.sockets.iter().map(|s| s.port).collect();
        let wsl_any_running = wsl_scan.distros.iter().any(|d| d.running);

        let mut pending = self.pending_removals.lock().await;
        for key in &live_keys {
            pending.remove(key);
        }
        let mut active_managed: Vec<ManagedRuleRecord> = Vec::new();
        let mut to_delete_netsh: Vec<(String, u16)> = Vec::new();
        let mut to_close_fw_ports: Vec<u16> = Vec::new();
        let mut to_stop_bridges: Vec<u16> = Vec::new();
        let mut mutated_netsh = false;

        for old in &existing_managed {
            let key = managed_key(&old.distro, old.connect_port);
            if live_keys.contains(&key) {
                continue;
            }
            if pinned_rule_keys.contains(&(old.listen_addr.clone(), old.listen_port)) {
                pending.remove(&key);
                reserved_listen_ports.insert(old.listen_port);
                active_managed.push(old.clone());
                continue;
            }
            let grace_secs = if old.policy_id.starts_with("pin:") {
                15
            } else {
                policies
                    .iter()
                    .find(|p| p.id == old.policy_id)
                    .map(|p| p.grace_period_secs)
                    .unwrap_or(15)
            };

            let (started_at, _) = *pending
                .entry(key.clone())
                .or_insert_with(|| (Instant::now(), grace_secs));

            if started_at.elapsed().as_secs() >= grace_secs {
                pending.remove(&key);
                match old.transport {
                    RuleTransport::Netsh => {
                        to_delete_netsh.push((old.listen_addr.clone(), old.listen_port));
                        to_close_fw_ports.push(old.listen_port);
                    }
                    RuleTransport::LoopbackBridge => {
                        to_stop_bridges.push(old.listen_port);
                    }
                }
            } else {
                reserved_listen_ports.insert(old.listen_port);
                active_managed.push(old.clone());
            }
        }

        // Handle idle manual/legacy netsh rules when on-demand cleanup is enabled
        if settings.auto_cleanup_idle_rules && wsl_any_running {
            let mut active_idle_keys = HashSet::new();
            for (la, lp, _, cp) in &netsh_rows {
                let Ok(lp_u16) = lp.parse::<u16>() else { continue };
                let Ok(cp_u16) = cp.parse::<u16>() else { continue };
                if existing_managed_keys.contains(&(la.clone(), lp_u16)) {
                    continue;
                }
                let ik = idle_key(la, lp_u16);
                if pinned_rule_keys.contains(&(la.clone(), lp_u16))
                    || live_wsl_ports_all.contains(&cp_u16)
                {
                    pending.remove(&ik);
                    continue;
                }
                active_idle_keys.insert(ik.clone());
                let (started_at, _) = *pending.entry(ik.clone()).or_insert_with(|| (Instant::now(), 15));
                if started_at.elapsed().as_secs() >= 15 {
                    pending.remove(&ik);
                    to_delete_netsh.push((la.clone(), lp_u16));
                    to_close_fw_ports.push(lp_u16);
                }
            }
            pending.retain(|k, _| !k.starts_with("idle::") || active_idle_keys.contains(k));
        } else {
            pending.retain(|k, _| !k.starts_with("idle::"));
        }
        drop(pending);

        let mut to_add_netsh: Vec<(String, u16, String, u16)> = Vec::new();
        let mut to_sync_netsh: Vec<(netsh::SyncRuleTarget, String)> = Vec::new();
        let mut new_conflicts: HashMap<String, ConflictRecord> = HashMap::new();
        let mut policy_lan_ports: HashMap<String, Vec<u16>> = HashMap::new();

        for act in desired {
            // Do not hijack manual netsh rules on the preferred listen port or connect port
            if manual_netsh_ports.contains(&("0.0.0.0".to_string(), act.preferred_listen))
                || manual_netsh_ports.contains(&("*".to_string(), act.preferred_listen))
                || manual_connect_ports.contains(&act.connect_port)
            {
                continue;
            }

            if act.wsl_bind == WslBindScope::Loopback {
                if act.visibility == ServiceVisibility::Lan {
                    let existing_bridge_prev = existing_managed_map.get(&act.key).filter(|prev| {
                        prev.transport == RuleTransport::LoopbackBridge
                            && should_reuse_managed_port(
                                prev.listen_port,
                                prev.avoided_from,
                                act.preferred_listen,
                            )
                            && !reserved_listen_ports.contains(&prev.listen_port)
                    });
                    let (chosen_port, avoided_from) = if let Some(prev) = existing_bridge_prev {
                        if prev.avoided_from == Some(act.preferred_listen)
                            && is_preferred_port_free(
                                &win_snap,
                                act.preferred_listen,
                                &reserved_listen_ports,
                            )
                        {
                            to_stop_bridges.push(prev.listen_port);
                            (act.preferred_listen, None)
                        } else {
                            (prev.listen_port, prev.avoided_from)
                        }
                    } else if win_snap.is_port_occupied_by_other(act.preferred_listen).is_some()
                        || win_snap.is_in_excluded_range(act.preferred_listen)
                        || reserved_listen_ports.contains(&act.preferred_listen)
                    {
                        if act.auto_avoid {
                            match win_snap.find_free_port(act.preferred_listen, &reserved_listen_ports) {
                                Some(p) => (
                                    p,
                                    if p != act.preferred_listen {
                                        Some(act.preferred_listen)
                                    } else {
                                        None
                                    },
                                ),
                                None => continue,
                            }
                        } else {
                            new_conflicts.insert(
                                act.key.clone(),
                                ConflictRecord {
                                    pid: win_snap.is_port_occupied_by_other(act.preferred_listen),
                                    excluded: win_snap.is_in_excluded_range(act.preferred_listen),
                                },
                            );
                            continue;
                        }
                    } else {
                        (act.preferred_listen, None)
                    };

                    if self
                        .bridge
                        .start_bridge(chosen_port, act.connect_port, &win_snap.lan_ips)
                        .await
                        .is_ok()
                    {
                        reserved_listen_ports.insert(chosen_port);
                        policy_lan_ports
                            .entry(act.policy_id.clone())
                            .or_default()
                            .push(chosen_port);
                        active_managed.push(ManagedRuleRecord {
                            listen_addr: "LAN".to_string(),
                            listen_port: chosen_port,
                            connect_addr: "127.0.0.1".to_string(),
                            connect_port: act.connect_port,
                            distro: act.distro,
                            policy_id: act.policy_id,
                            transport: RuleTransport::LoopbackBridge,
                            wsl_bind: WslBindScope::Loopback,
                            avoided_from,
                        });
                    }
                } else if let Some(prev) = existing_managed_map.get(&act.key) {
                    if prev.transport == RuleTransport::LoopbackBridge {
                        to_stop_bridges.push(prev.listen_port);
                    }
                }
                continue;
            }

            // WslBindScope::Any -> netsh portproxy
            if act.connect_addr.is_empty() {
                continue;
            }

            let existing_rec = existing_managed_map.get(&act.key);
            if let Some(prev) = existing_rec {
                if prev.transport == RuleTransport::LoopbackBridge {
                    to_stop_bridges.push(prev.listen_port);
                }
            }

            let (listen_port, avoided_from) = if let Some(prev) = existing_rec.filter(|p| {
                p.transport == RuleTransport::Netsh
                    && should_reuse_managed_port(
                        p.listen_port,
                        p.avoided_from,
                        act.preferred_listen,
                    )
            }) {
                if prev.avoided_from == Some(act.preferred_listen)
                    && is_preferred_port_free(
                        &win_snap,
                        act.preferred_listen,
                        &reserved_listen_ports,
                    )
                {
                    to_delete_netsh.push((prev.listen_addr.clone(), prev.listen_port));
                    to_close_fw_ports.push(prev.listen_port);
                    (act.preferred_listen, None)
                } else {
                    let conflict = win_snap.is_port_occupied_by_other(prev.listen_port);
                    let excluded = win_snap.is_in_excluded_range(prev.listen_port);
                    if conflict.is_some() || excluded {
                        if act.auto_avoid {
                            if let Some(alt) = win_snap.find_free_port(act.preferred_listen, &reserved_listen_ports) {
                                to_delete_netsh.push((prev.listen_addr.clone(), prev.listen_port));
                                (alt, if alt != act.preferred_listen { Some(act.preferred_listen) } else { None })
                            } else {
                                continue;
                            }
                        } else {
                            new_conflicts.insert(act.key.clone(), ConflictRecord { pid: conflict, excluded });
                            continue;
                        }
                    } else {
                        (prev.listen_port, prev.avoided_from)
                    }
                }
            } else {
                let conflict = win_snap.is_port_occupied_by_other(act.preferred_listen);
                let excluded = win_snap.is_in_excluded_range(act.preferred_listen);
                let reserved = reserved_listen_ports.contains(&act.preferred_listen);
                if conflict.is_some() || excluded || reserved {
                    if act.auto_avoid {
                        match win_snap.find_free_port(act.preferred_listen, &reserved_listen_ports) {
                            Some(alt) => (
                                alt,
                                if alt != act.preferred_listen {
                                    Some(act.preferred_listen)
                                } else {
                                    None
                                },
                            ),
                            None => continue,
                        }
                    } else {
                        new_conflicts.insert(act.key.clone(), ConflictRecord { pid: conflict, excluded });
                        continue;
                    }
                } else {
                    (act.preferred_listen, None)
                }
            };

            reserved_listen_ports.insert(listen_port);

            let live_netsh_entry = netsh_rows.iter().find(|(la, lp, _, _)| {
                la == "0.0.0.0" && lp.parse::<u16>().ok() == Some(listen_port)
            });

            match live_netsh_entry {
                Some((_, _, ca, cp)) if ca == &act.connect_addr && cp == &act.connect_port.to_string() => {}
                Some(_) => {
                    to_sync_netsh.push((
                        netsh::SyncRuleTarget {
                            listen_addr: "0.0.0.0".to_string(),
                            listen_port: listen_port.to_string(),
                            connect_port: act.connect_port.to_string(),
                        },
                        act.connect_addr.clone(),
                    ));
                }
                None => {
                    to_add_netsh.push((
                        "0.0.0.0".to_string(),
                        listen_port,
                        act.connect_addr.clone(),
                        act.connect_port,
                    ));
                }
            }

            if act.visibility == ServiceVisibility::Lan {
                policy_lan_ports
                    .entry(act.policy_id.clone())
                    .or_default()
                    .push(listen_port);
            }

            active_managed.push(ManagedRuleRecord {
                listen_addr: "0.0.0.0".to_string(),
                listen_port,
                connect_addr: act.connect_addr,
                connect_port: act.connect_port,
                distro: act.distro,
                policy_id: act.policy_id,
                transport: RuleTransport::Netsh,
                wsl_bind: WslBindScope::Any,
                avoided_from,
            });
        }

        let default_wsl_ip = wsl_scan
            .distros
            .iter()
            .find(|d| d.running && d.ip.is_some())
            .and_then(|d| d.ip.clone());
        let mut pinned_rule_lan_ports: Vec<u16> = Vec::new();
        for pr in &pinned_rules {
            if pr.allow_lan {
                pinned_rule_lan_ports.push(pr.listen_port);
            }
            let exists_in_netsh = netsh_rows.iter().any(|(la, lp, _, _)| {
                la == &pr.listen_addr && lp.parse::<u16>().ok() == Some(pr.listen_port)
            });
            let queued = to_add_netsh
                .iter()
                .any(|(la, lp, _, _)| la == &pr.listen_addr && *lp == pr.listen_port);
            if !exists_in_netsh && !queued {
                if let Some(ip) = &default_wsl_ip {
                    to_add_netsh.push((
                        pr.listen_addr.clone(),
                        pr.listen_port,
                        ip.clone(),
                        pr.connect_port,
                    ));
                }
            }
        }

        // Clean up bridges no longer in active_managed
        let active_bridge_ports: HashSet<u16> = active_managed
            .iter()
            .filter(|m| m.transport == RuleTransport::LoopbackBridge)
            .map(|m| m.listen_port)
            .collect();
        for b in self.bridge.active_bridges().await {
            if !active_bridge_ports.contains(&b.listen_port) {
                to_stop_bridges.push(b.listen_port);
            }
        }
        for p in to_stop_bridges {
            self.bridge.stop_bridge(p).await;
        }

        // Remove stale netsh entries that belonged to managed rules no longer in active_managed
        let active_netsh_ports: HashSet<(String, u16)> = active_managed
            .iter()
            .filter(|m| m.transport == RuleTransport::Netsh)
            .map(|m| (m.listen_addr.clone(), m.listen_port))
            .collect();
        for old in &existing_managed {
            if old.transport == RuleTransport::Netsh
                && !active_netsh_ports.contains(&(old.listen_addr.clone(), old.listen_port))
                && !to_delete_netsh.contains(&(old.listen_addr.clone(), old.listen_port))
            {
                to_delete_netsh.push((old.listen_addr.clone(), old.listen_port));
            }
        }

        if !to_delete_netsh.is_empty() {
            let _ = netsh::delete_rules_batch(&to_delete_netsh).await;
            if !to_close_fw_ports.is_empty() {
                let _ = tokio::task::spawn_blocking(move || close_firewall_ports(&to_close_fw_ports)).await;
            }
            mutated_netsh = true;
        }
        if !to_add_netsh.is_empty() {
            let _ = netsh::add_rules_batch(&to_add_netsh).await;
            mutated_netsh = true;
        }
        if !to_sync_netsh.is_empty() {
            // Group by destination IP
            let mut by_ip: HashMap<String, Vec<netsh::SyncRuleTarget>> = HashMap::new();
            for (t, ip) in to_sync_netsh {
                by_ip.entry(ip).or_default().push(t);
            }
            for (ip, list) in by_ip {
                let _ = netsh::sync_rules_batch(&list, &ip).await;
            }
            mutated_netsh = true;
        }

        // Sync policy firewall rules (zero PowerShell calls when policy LAN signatures are unchanged)
        let mut desired_fw_policies: Vec<(String, String)> = Vec::new();
        if !settings.auto_forward_paused {
            for pol in &policies {
                if !pol.enabled || pol.visibility != ServiceVisibility::Lan {
                    continue;
                }
                if pol.match_type == PolicyMatchType::PortRange {
                    if let Ok(mut ports) = parse_port_spec(&pol.ports) {
                        let ex: HashSet<u16> = pol.exclude_ports.iter().copied().collect();
                        ports = subtract_port_sets(&ports, &ex);
                        if let Some(extra) = policy_lan_ports.get(&pol.id) {
                            for &p in extra {
                                if !ports.contains(&p) {
                                    ports.push(p);
                                }
                            }
                            ports.sort_unstable();
                        }
                        if !ports.is_empty() {
                            desired_fw_policies
                                .push((pol.id.clone(), format_compact_port_spec(&ports)));
                        }
                    }
                } else if let Some(ports) = policy_lan_ports.get(&pol.id) {
                    if !ports.is_empty() {
                        desired_fw_policies
                            .push((pol.id.clone(), format_compact_port_spec(ports)));
                    }
                }
            }
        }
        let mut pinned_lan_ports: Vec<u16> = Vec::new();
        pinned_lan_ports.extend(pinned_rule_lan_ports);
        for pin in &pinned {
            if pin.visibility == ServiceVisibility::Lan {
                let pid = pin_policy_id(&pin.id);
                if let Some(ports) = policy_lan_ports.get(&pid) {
                    pinned_lan_ports.extend(ports.iter().copied());
                }
            }
        }
        if !pinned_lan_ports.is_empty() {
            desired_fw_policies.push((
                "Pinned".to_string(),
                format_compact_port_spec(&pinned_lan_ports),
            ));
        }
        let mutated_fw = self.sync_policy_fw_cached(&desired_fw_policies).await;

        *self.conflicts.lock().await = new_conflicts;
        {
            let mut guard = self.policy_store.write().await;
            if guard.managed.rules != active_managed {
                guard.managed.rules = active_managed;
                let _ = guard.save_managed();
            }
        }

        if mutated_netsh {
            let (rows, _, _) = tokio::task::spawn_blocking(show_all_rules)
                .await
                .unwrap_or_default();
            *self.cached_netsh.write().await = rows;
            let win = tokio::task::spawn_blocking(collect_win_net_snapshot)
                .await
                .unwrap_or_default();
            *self.cached_win_net.write().await = win;
        }
        if mutated_netsh || mutated_fw {
            let (fw, _, _) = tokio::task::spawn_blocking(gather_firewall_rules)
                .await
                .unwrap_or_default();
            *self.cached_fw.write().await = fw;
        }

        let _ = app.emit("services-updated", ());
    }

    async fn sync_policy_fw_cached(&self, desired: &[(String, String)]) -> bool {
        let mut sorted = desired.to_vec();
        sorted.sort();
        let sig = sorted
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(";");
        let mut last = self.last_policy_fw_sig.lock().await;
        if last.as_deref() == Some(sig.as_str()) {
            return false;
        }
        let existing_fw = self.cached_fw.read().await.clone();
        let cloned = sorted.clone();
        match tokio::task::spawn_blocking(move || {
            sync_policy_firewall_rules_with_existing(&existing_fw, &cloned)
        })
        .await
        {
            Ok(Ok(mutated)) => {
                *last = Some(sig);
                mutated
            }
            _ => false,
        }
    }

    pub async fn set_service_visibility(
        &self,
        app: &AppHandle,
        distro: String,
        connect_port: u16,
        visibility: ServiceVisibility,
        alias: Option<String>,
        service_name: Option<String>,
    ) -> Result<(), String> {
        let mut refresh_fw = false;
        let existing_manual_port = {
            let netsh_rows = self.cached_netsh.read().await;
            let managed = &self.policy_store.read().await.managed.rules;
            let managed_set: HashSet<(String, u16)> = managed
                .iter()
                .filter(|m| m.transport == RuleTransport::Netsh)
                .map(|m| (m.listen_addr.clone(), m.listen_port))
                .collect();
            netsh_rows.iter().find_map(|(la, lp, _, cp)| {
                let lp_u16 = lp.parse::<u16>().ok()?;
                let cp_u16 = cp.parse::<u16>().ok()?;
                if cp_u16 == connect_port && !managed_set.contains(&(la.clone(), lp_u16)) {
                    Some((la.clone(), lp_u16))
                } else {
                    None
                }
            })
        };

        if visibility == ServiceVisibility::Stopped {
            if let Some((la, lp)) = existing_manual_port {
                netsh::delete_rules_batch(&[(la, lp)]).await?;
                let _ = tokio::task::spawn_blocking(move || close_firewall_ports(&[lp])).await;
            }
            let mut guard = self.policy_store.write().await;
            if let Some(pin) = guard
                .data
                .pinned
                .iter_mut()
                .find(|p| p.distro.eq_ignore_ascii_case(&distro) && p.connect_port == connect_port)
            {
                pin.visibility = ServiceVisibility::Stopped;
                guard.save_policies()?;
            }
        } else {
            // If user already had a manual rule, update its firewall directly
            if let Some((_, lp)) = existing_manual_port {
                let res = if visibility == ServiceVisibility::Lan {
                    tokio::task::spawn_blocking(move || open_firewall_ports(&[lp])).await
                } else {
                    tokio::task::spawn_blocking(move || close_firewall_ports(&[lp])).await
                };
                if let Ok(Err(e)) = res {
                    return Err(e);
                }
                refresh_fw = true;
            } else {
                // Upsert pinned service preference so reconciler maintains exact user intent
                let mut guard = self.policy_store.write().await;
                if let Some(pin) = guard
                    .data
                    .pinned
                    .iter_mut()
                    .find(|p| p.distro.eq_ignore_ascii_case(&distro) && p.connect_port == connect_port)
                {
                    pin.visibility = visibility;
                } else {
                    let id = format!(
                        "{}-{}",
                        distro.to_lowercase().replace(' ', "_"),
                        connect_port
                    );
                    guard.data.pinned.push(PinnedService {
                        id,
                        distro: distro.clone(),
                        connect_port,
                        preferred_listen_port: connect_port,
                        alias: alias.unwrap_or_default(),
                        service_name: service_name.unwrap_or_else(|| format!("port-{connect_port}")),
                        visibility,
                        auto_avoid_conflict: true,
                    });
                }
                guard.save_policies()?;
            }
        }

        if refresh_fw {
            let (fw, _, _) = tokio::task::spawn_blocking(gather_firewall_rules)
                .await
                .unwrap_or_default();
            *self.cached_fw.write().await = fw;
        }

        self.reconcile(app, false).await;
        Ok(())
    }

    pub async fn set_services_visibility_batch(
        &self,
        app: &AppHandle,
        items: Vec<ServiceVisibilityItem>,
        visibility: ServiceVisibility,
    ) -> Result<usize, String> {
        if items.is_empty() {
            return Ok(0);
        }

        let (netsh_rows, managed_rules, fw_rules) = {
            let rows = self.cached_netsh.read().await.clone();
            let fw = self.cached_fw.read().await.clone();
            let guard = self.policy_store.read().await;
            (rows, guard.managed.rules.clone(), fw)
        };
        let fw_bitmap = FirewallBitmap::from_rules(&fw_rules);
        let managed_set: HashSet<(String, u16)> = managed_rules
            .iter()
            .filter(|m| m.transport == RuleTransport::Netsh)
            .map(|m| (m.listen_addr.clone(), m.listen_port))
            .collect();

        let mut manual_targets_to_delete: Vec<(String, u16)> = Vec::new();
        let mut fw_ports_open: Vec<u16> = Vec::new();
        let mut fw_ports_close: Vec<u16> = Vec::new();
        let mut fw_open_set: HashSet<u16> = HashSet::new();
        let mut fw_close_set: HashSet<u16> = HashSet::new();
        let mut pin_updates: Vec<(ServiceVisibilityItem, Option<(String, u16)>, bool)> = Vec::new();

        for item in &items {
            let manual = netsh_rows.iter().find_map(|(la, lp, _, cp)| {
                let lp_u16 = lp.parse::<u16>().ok()?;
                let cp_u16 = cp.parse::<u16>().ok()?;
                if cp_u16 == item.connect_port && !managed_set.contains(&(la.clone(), lp_u16)) {
                    Some((la.clone(), lp_u16))
                } else {
                    None
                }
            });
            let mut item_fw_changed = false;
            if visibility == ServiceVisibility::Stopped {
                if let Some((la, lp)) = &manual {
                    manual_targets_to_delete.push((la.clone(), *lp));
                    if fw_bitmap.is_open(*lp) && fw_close_set.insert(*lp) {
                        fw_ports_close.push(*lp);
                    }
                    item_fw_changed = true;
                }
            } else if let Some((_, lp)) = &manual {
                if visibility == ServiceVisibility::Lan {
                    if !fw_bitmap.is_open(*lp) {
                        if fw_open_set.insert(*lp) {
                            fw_ports_open.push(*lp);
                        }
                        item_fw_changed = true;
                    }
                } else if fw_bitmap.is_open(*lp) {
                    if fw_close_set.insert(*lp) {
                        fw_ports_close.push(*lp);
                    }
                    item_fw_changed = true;
                }
            }
            pin_updates.push((item.clone(), manual, item_fw_changed));
        }

        let mut mutated_count = 0usize;
        if !manual_targets_to_delete.is_empty() {
            netsh::delete_rules_batch(&manual_targets_to_delete).await?;
        }
        let mut refresh_fw = false;
        if !fw_ports_open.is_empty() {
            tokio::task::spawn_blocking(move || open_firewall_ports(&fw_ports_open))
                .await
                .map_err(|e| e.to_string())??;
            refresh_fw = true;
        }
        if !fw_ports_close.is_empty() {
            let _ = tokio::task::spawn_blocking(move || close_firewall_ports(&fw_ports_close)).await;
            refresh_fw = true;
        }

        {
            let mut guard = self.policy_store.write().await;
            let mut changed = false;
            for (item, manual, item_mutated) in pin_updates {
                if item_mutated {
                    mutated_count += 1;
                }
                if manual.is_some() && visibility != ServiceVisibility::Stopped {
                    continue;
                }
                if let Some(pin) = guard.data.pinned.iter_mut().find(|p| {
                    p.distro.eq_ignore_ascii_case(&item.distro)
                        && p.connect_port == item.connect_port
                }) {
                    if pin.visibility != visibility {
                        pin.visibility = visibility;
                        changed = true;
                        if !item_mutated {
                            mutated_count += 1;
                        }
                    }
                } else if visibility != ServiceVisibility::Stopped {
                    let id = format!(
                        "{}-{}",
                        item.distro.to_lowercase().replace(' ', "_"),
                        item.connect_port
                    );
                    guard.data.pinned.push(PinnedService {
                        id,
                        distro: item.distro,
                        connect_port: item.connect_port,
                        preferred_listen_port: item.connect_port,
                        alias: item.alias.unwrap_or_default(),
                        service_name: item
                            .service_name
                            .unwrap_or_else(|| format!("port-{}", item.connect_port)),
                        visibility,
                        auto_avoid_conflict: true,
                    });
                    changed = true;
                    if !item_mutated {
                        mutated_count += 1;
                    }
                }
            }
            if changed {
                guard.save_policies()?;
            }
        }

        if refresh_fw {
            let (fw, _, _) = tokio::task::spawn_blocking(gather_firewall_rules)
                .await
                .unwrap_or_default();
            *self.cached_fw.write().await = fw;
        }

        if mutated_count == 0 {
            return Ok(0);
        }

        self.reconcile(app, false).await;
        Ok(mutated_count)
    }

    async fn resolve_service_display_name(&self, distro: &str, port: u16) -> String {
        let wsl_scan = self.cached_wsl.read().await;
        let containers = self.cached_docker.read().await;
        let dm = find_docker_matches(&containers, port);
        if let Some(first) = dm.first() {
            return first.name.clone();
        }
        if let Some(sock) = wsl_scan
            .sockets
            .iter()
            .find(|s| s.distro.eq_ignore_ascii_case(distro) && s.port == port)
        {
            match (&sock.framework, &sock.project_dir, &sock.process_name) {
                (Some(fw), Some(dir), _) => return format!("{fw} · {dir}"),
                (Some(fw), None, _) => return fw.clone(),
                (None, Some(dir), Some(proc_name)) => return format!("{proc_name} · {dir}"),
                (None, None, Some(proc_name)) => return proc_name.clone(),
                _ => {}
            }
        }
        format!("port-{port}")
    }

    pub async fn update_rule(
        &self,
        app: &AppHandle,
        payload: UpdateRulePayload,
    ) -> Result<(), String> {
        if payload.new_listen_port == 0 || payload.new_connect_port == 0 {
            return Err("Ports must be between 1 and 65535".to_string());
        }

        self.refresh_fast_sources().await;

        let netsh_rows = self.cached_netsh.read().await.clone();
        let win_snap = self.cached_win_net.read().await.clone();
        let bridges = self.bridge.active_bridges().await;

        let managed_rec = {
            let guard = self.policy_store.read().await;
            guard
                .managed
                .rules
                .iter()
                .find(|m| match payload.old_transport {
                    RuleTransport::LoopbackBridge => {
                        m.transport == RuleTransport::LoopbackBridge
                            && m.listen_port == payload.old_listen_port
                    }
                    RuleTransport::Netsh => {
                        m.transport == RuleTransport::Netsh
                            && m.listen_addr == payload.old_listen_addr
                            && m.listen_port == payload.old_listen_port
                    }
                })
                .cloned()
        };

        if payload.old_transport == RuleTransport::LoopbackBridge {
            if payload.new_listen_port == payload.old_listen_port {
                return Ok(());
            }
            check_port_availability(
                "LAN",
                payload.new_listen_port,
                None,
                Some(payload.old_listen_port),
                true,
                &netsh_rows,
                &bridges,
                &win_snap,
            )?;

            let (distro, connect_port) = if let Some(rec) = &managed_rec {
                (rec.distro.clone(), rec.connect_port)
            } else if let Some(b) = bridges
                .iter()
                .find(|b| b.listen_port == payload.old_listen_port)
            {
                let fallback_distro = {
                    let wsl_scan = self.cached_wsl.read().await;
                    wsl_scan
                        .sockets
                        .iter()
                        .find(|s| s.port == b.target_port)
                        .map(|s| s.distro.clone())
                        .or_else(|| wsl_scan.distros.first().map(|d| d.name.clone()))
                        .unwrap_or_else(|| "Ubuntu".to_string())
                };
                (fallback_distro, b.target_port)
            } else {
                return Err("Loopback bridge rule not found".to_string());
            };

            self.bridge
                .start_bridge(payload.new_listen_port, connect_port, &win_snap.lan_ips)
                .await?;
            self.bridge.stop_bridge(payload.old_listen_port).await;

            let derived_name = self.resolve_service_display_name(&distro, connect_port).await;
            {
                let mut guard = self.policy_store.write().await;
                let prev_len = guard.managed.rules.len();
                let target_key = managed_key(&distro, connect_port);
                guard.managed.rules.retain(|m| {
                    managed_key(&m.distro, m.connect_port) != target_key
                        && !(m.transport == RuleTransport::LoopbackBridge
                            && m.listen_port == payload.old_listen_port)
                });
                if guard.managed.rules.len() != prev_len {
                    guard.save_managed()?;
                }

                if let Some(pin) = guard.data.pinned.iter_mut().find(|p| {
                    p.distro.eq_ignore_ascii_case(&distro) && p.connect_port == connect_port
                }) {
                    pin.preferred_listen_port = payload.new_listen_port;
                    pin.visibility = ServiceVisibility::Lan;
                    pin.auto_avoid_conflict = false;
                } else {
                    let id = format!(
                        "{}-{}",
                        distro.to_lowercase().replace(' ', "_"),
                        connect_port
                    );
                    guard.data.pinned.push(PinnedService {
                        id,
                        distro,
                        connect_port,
                        preferred_listen_port: payload.new_listen_port,
                        alias: String::new(),
                        service_name: derived_name,
                        visibility: ServiceVisibility::Lan,
                        auto_avoid_conflict: false,
                    });
                }
                guard.save_policies()?;
            }

            self.refresh_fast_sources().await;
            self.reconcile(app, false).await;
            return Ok(());
        }

        let new_la = validate_listen_addr(&payload.new_listen_addr)?;
        let new_ca = validate_ipv4_addr(&payload.new_connect_addr)?;

        if let Some(rec) = managed_rec.as_ref().filter(|rec| {
            new_la == "0.0.0.0" && new_ca == rec.connect_addr && payload.new_connect_port == rec.connect_port
        }) {
            if payload.new_listen_port != payload.old_listen_port {
                check_port_availability(
                    &new_la,
                    payload.new_listen_port,
                    Some((&payload.old_listen_addr, payload.old_listen_port)),
                    None,
                    true,
                    &netsh_rows,
                    &bridges,
                    &win_snap,
                )?;
                let old_exists = netsh_rows.iter().any(|(la, lp, _, _)| {
                    la == &payload.old_listen_addr
                        && lp.parse::<u16>().ok() == Some(payload.old_listen_port)
                });
                if old_exists {
                    netsh::delete_rules_batch(&[(
                        payload.old_listen_addr.clone(),
                        payload.old_listen_port,
                    )])
                    .await?;
                }
                if !is_port_in_use_elsewhere(
                    payload.old_listen_port,
                    Some((&payload.old_listen_addr, payload.old_listen_port)),
                    &netsh_rows,
                    &bridges,
                ) {
                    let old_lp = payload.old_listen_port;
                    let _ = tokio::task::spawn_blocking(move || close_firewall_ports(&[old_lp]))
                        .await;
                }
            }

            let derived_name = self
                .resolve_service_display_name(&rec.distro, rec.connect_port)
                .await;
            let new_vis = if payload.allow_lan {
                ServiceVisibility::Lan
            } else {
                ServiceVisibility::Local
            };
            {
                let mut guard = self.policy_store.write().await;
                let target_key = managed_key(&rec.distro, rec.connect_port);
                let prev_len = guard.managed.rules.len();
                guard
                    .managed
                    .rules
                    .retain(|m| managed_key(&m.distro, m.connect_port) != target_key);
                if guard.managed.rules.len() != prev_len {
                    guard.save_managed()?;
                }

                if let Some(pr) = guard.data.pinned_rules.iter_mut().find(|r| {
                    r.listen_addr == payload.old_listen_addr
                        && r.listen_port == payload.old_listen_port
                }) {
                    pr.listen_addr = new_la;
                    pr.listen_port = payload.new_listen_port;
                    pr.connect_port = payload.new_connect_port;
                    pr.allow_lan = payload.allow_lan;
                }

                if let Some(pin) = guard.data.pinned.iter_mut().find(|p| {
                    p.distro.eq_ignore_ascii_case(&rec.distro)
                        && p.connect_port == rec.connect_port
                }) {
                    pin.preferred_listen_port = payload.new_listen_port;
                    pin.visibility = new_vis;
                    pin.auto_avoid_conflict = false;
                } else {
                    let id = format!(
                        "{}-{}",
                        rec.distro.to_lowercase().replace(' ', "_"),
                        rec.connect_port
                    );
                    guard.data.pinned.push(PinnedService {
                        id,
                        distro: rec.distro.clone(),
                        connect_port: rec.connect_port,
                        preferred_listen_port: payload.new_listen_port,
                        alias: String::new(),
                        service_name: derived_name,
                        visibility: new_vis,
                        auto_avoid_conflict: false,
                    });
                }
                guard.save_policies()?;
            }

            self.refresh_fast_sources().await;
            self.reconcile(app, false).await;
            return Ok(());
        }

        let endpoint_changed =
            new_la != payload.old_listen_addr || payload.new_listen_port != payload.old_listen_port;
        if endpoint_changed {
            check_port_availability(
                &new_la,
                payload.new_listen_port,
                Some((&payload.old_listen_addr, payload.old_listen_port)),
                None,
                false,
                &netsh_rows,
                &bridges,
                &win_snap,
            )?;
            let res = netsh::add_rules_batch(&[(
                new_la.clone(),
                payload.new_listen_port,
                new_ca.clone(),
                payload.new_connect_port,
            )])
            .await?;
            if res.succeeded == 0 {
                return Err(res.failed.join("; "));
            }
            let old_exists = netsh_rows.iter().any(|(la, lp, _, _)| {
                la == &payload.old_listen_addr
                    && lp.parse::<u16>().ok() == Some(payload.old_listen_port)
            });
            if old_exists {
                let _ = netsh::delete_rules_batch(&[(
                    payload.old_listen_addr.clone(),
                    payload.old_listen_port,
                )])
                .await?;
            }
        } else {
            netsh::upsert_rule(
                &new_la,
                payload.new_listen_port,
                &new_ca,
                payload.new_connect_port,
            )
            .await?;
        }

        {
            let mut guard = self.policy_store.write().await;
            let mut policies_changed = false;
            if let Some(rec) = &managed_rec {
                let target_key = managed_key(&rec.distro, rec.connect_port);
                let prev_len = guard.managed.rules.len();
                guard
                    .managed
                    .rules
                    .retain(|m| managed_key(&m.distro, m.connect_port) != target_key);
                if guard.managed.rules.len() != prev_len {
                    guard.save_managed()?;
                }
                if rec.connect_port != payload.new_connect_port && rec.policy_id.starts_with("pin:")
                {
                    if let Some(pin) = guard.data.pinned.iter_mut().find(|p| {
                        p.distro.eq_ignore_ascii_case(&rec.distro)
                            && p.connect_port == rec.connect_port
                    }) {
                        pin.visibility = ServiceVisibility::Stopped;
                        policies_changed = true;
                    }
                }
            }
            if let Some(pr) = guard.data.pinned_rules.iter_mut().find(|r| {
                r.listen_addr == payload.old_listen_addr && r.listen_port == payload.old_listen_port
            }) {
                pr.listen_addr = new_la;
                pr.listen_port = payload.new_listen_port;
                pr.connect_port = payload.new_connect_port;
                pr.allow_lan = payload.allow_lan;
                policies_changed = true;
            }
            if policies_changed {
                guard.save_policies()?;
            }
        }

        if payload.old_listen_port != payload.new_listen_port
            && !is_port_in_use_elsewhere(
                payload.old_listen_port,
                Some((&payload.old_listen_addr, payload.old_listen_port)),
                &netsh_rows,
                &bridges,
            )
        {
            let old_lp = payload.old_listen_port;
            let _ = tokio::task::spawn_blocking(move || close_firewall_ports(&[old_lp])).await;
        }
        let new_lp = payload.new_listen_port;
        let allow_lan = payload.allow_lan;
        tokio::task::spawn_blocking(move || {
            if allow_lan {
                open_firewall_ports(&[new_lp])
            } else {
                close_firewall_ports(&[new_lp])
            }
        })
        .await
        .map_err(|e| e.to_string())??;

        self.refresh_fast_sources().await;
        self.reconcile(app, false).await;
        Ok(())
    }

    pub async fn update_service_listen_port(
        &self,
        app: &AppHandle,
        distro: String,
        connect_port: u16,
        new_listen_port: u16,
        alias: Option<String>,
        service_name: Option<String>,
    ) -> Result<(), String> {
        if new_listen_port == 0 {
            return Err("Ports must be between 1 and 65535".to_string());
        }

        self.refresh_fast_sources().await;

        let (netsh_rows, fw_rules, win_snap, bridges, managed_rules) = {
            let rows = self.cached_netsh.read().await.clone();
            let fw = self.cached_fw.read().await.clone();
            let win = self.cached_win_net.read().await.clone();
            let b = self.bridge.active_bridges().await;
            let guard = self.policy_store.read().await;
            (rows, fw, win, b, guard.managed.rules.clone())
        };
        let fw_bitmap = FirewallBitmap::from_rules(&fw_rules);
        let managed_set: HashSet<(String, u16)> = managed_rules
            .iter()
            .filter(|m| m.transport == RuleTransport::Netsh)
            .map(|m| (m.listen_addr.clone(), m.listen_port))
            .collect();

        let existing_manual = netsh_rows.iter().find_map(|(la, lp, ca, cp)| {
            let lp_u16 = lp.parse::<u16>().ok()?;
            let cp_u16 = cp.parse::<u16>().ok()?;
            if cp_u16 == connect_port && !managed_set.contains(&(la.clone(), lp_u16)) {
                Some((la.clone(), lp_u16, ca.clone()))
            } else {
                None
            }
        });

        if let Some((old_la, old_lp, old_ca)) = existing_manual {
            if old_lp == new_listen_port {
                return Ok(());
            }
            check_port_availability(
                &old_la,
                new_listen_port,
                Some((&old_la, old_lp)),
                None,
                true,
                &netsh_rows,
                &bridges,
                &win_snap,
            )?;
            return self
                .update_rule(
                    app,
                    UpdateRulePayload {
                        old_listen_addr: old_la.clone(),
                        old_listen_port: old_lp,
                        old_transport: RuleTransport::Netsh,
                        new_listen_addr: old_la,
                        new_listen_port,
                        new_connect_addr: old_ca,
                        new_connect_port: connect_port,
                        allow_lan: fw_bitmap.is_open(old_lp),
                    },
                )
                .await;
        }

        let target_key = managed_key(&distro, connect_port);
        let existing_managed = managed_rules
            .iter()
            .find(|m| managed_key(&m.distro, m.connect_port) == target_key)
            .cloned();

        let ignore_netsh = existing_managed
            .as_ref()
            .filter(|m| m.transport == RuleTransport::Netsh)
            .map(|m| (m.listen_addr.as_str(), m.listen_port));
        let ignore_bridge = existing_managed
            .as_ref()
            .filter(|m| m.transport == RuleTransport::LoopbackBridge)
            .map(|m| m.listen_port);

        if existing_managed.as_ref().map(|m| m.listen_port) != Some(new_listen_port) {
            check_port_availability(
                "0.0.0.0",
                new_listen_port,
                ignore_netsh,
                ignore_bridge,
                true,
                &netsh_rows,
                &bridges,
                &win_snap,
            )?;
        }

        let existing_pin_vis = {
            let guard = self.policy_store.read().await;
            guard
                .data
                .pinned
                .iter()
                .find(|p| p.distro.eq_ignore_ascii_case(&distro) && p.connect_port == connect_port)
                .map(|p| p.visibility)
        };
        let target_visibility = if let Some(vis) = existing_pin_vis.filter(|v| *v != ServiceVisibility::Stopped) {
            vis
        } else if let Some(m) = &existing_managed {
            if m.transport == RuleTransport::LoopbackBridge || fw_bitmap.is_open(m.listen_port) {
                ServiceVisibility::Lan
            } else {
                ServiceVisibility::Local
            }
        } else {
            existing_pin_vis.unwrap_or(ServiceVisibility::Stopped)
        };

        if let Some(m) = &existing_managed {
            if m.transport == RuleTransport::LoopbackBridge && m.listen_port != new_listen_port {
                self.bridge
                    .start_bridge(new_listen_port, connect_port, &win_snap.lan_ips)
                    .await?;
                self.bridge.stop_bridge(m.listen_port).await;
            } else if m.transport == RuleTransport::Netsh && m.listen_port != new_listen_port {
                let old_exists = netsh_rows.iter().any(|(la, lp, _, _)| {
                    la == &m.listen_addr && lp.parse::<u16>().ok() == Some(m.listen_port)
                });
                if old_exists {
                    netsh::delete_rules_batch(&[(m.listen_addr.clone(), m.listen_port)]).await?;
                }
                if !is_port_in_use_elsewhere(
                    m.listen_port,
                    Some((&m.listen_addr, m.listen_port)),
                    &netsh_rows,
                    &bridges,
                ) {
                    let old_lp = m.listen_port;
                    let _ = tokio::task::spawn_blocking(move || close_firewall_ports(&[old_lp]))
                        .await;
                }
            }
        }

        {
            let mut guard = self.policy_store.write().await;
            let prev_len = guard.managed.rules.len();
            guard
                .managed
                .rules
                .retain(|m| managed_key(&m.distro, m.connect_port) != target_key);
            if guard.managed.rules.len() != prev_len {
                guard.save_managed()?;
            }

            if let Some(m) = &existing_managed {
                if m.transport == RuleTransport::Netsh && m.listen_port != new_listen_port {
                    if let Some(pr) = guard.data.pinned_rules.iter_mut().find(|r| {
                        r.listen_addr == m.listen_addr && r.listen_port == m.listen_port
                    }) {
                        pr.listen_port = new_listen_port;
                    }
                }
            }

            if let Some(pin) = guard
                .data
                .pinned
                .iter_mut()
                .find(|p| p.distro.eq_ignore_ascii_case(&distro) && p.connect_port == connect_port)
            {
                pin.preferred_listen_port = new_listen_port;
                pin.visibility = target_visibility;
                pin.auto_avoid_conflict = false;
            } else {
                let id = format!(
                    "{}-{}",
                    distro.to_lowercase().replace(' ', "_"),
                    connect_port
                );
                guard.data.pinned.push(PinnedService {
                    id,
                    distro,
                    connect_port,
                    preferred_listen_port: new_listen_port,
                    alias: alias.unwrap_or_default(),
                    service_name: service_name.unwrap_or_else(|| format!("port-{connect_port}")),
                    visibility: target_visibility,
                    auto_avoid_conflict: false,
                });
            }
            guard.save_policies()?;
        }

        self.refresh_fast_sources().await;
        self.reconcile(app, false).await;
        Ok(())
    }

    pub async fn cleanup_idle_rules(&self, app: &AppHandle) -> Result<BatchSummary, String> {
        let _lock = self.reconcile_lock.lock().await;
        self.refresh_sources().await;

        let (wsl_scan, netsh_rows, pinned_rule_keys) = {
            let wsl = self.cached_wsl.read().await.clone();
            let rows = self.cached_netsh.read().await.clone();
            let guard = self.policy_store.read().await;
            let prk: HashSet<(String, u16)> = guard
                .data
                .pinned_rules
                .iter()
                .map(|r| (r.listen_addr.clone(), r.listen_port))
                .collect();
            (wsl, rows, prk)
        };
        let live_ports: HashSet<u16> = wsl_scan.sockets.iter().map(|s| s.port).collect();

        let mut targets: Vec<(String, u16)> = Vec::new();
        let mut fw_ports: Vec<u16> = Vec::new();
        for (la, lp, _, cp) in &netsh_rows {
            let Ok(lp_u16) = lp.parse::<u16>() else { continue };
            let Ok(cp_u16) = cp.parse::<u16>() else { continue };
            if pinned_rule_keys.contains(&(la.clone(), lp_u16)) {
                continue;
            }
            if !live_ports.contains(&cp_u16) {
                targets.push((la.clone(), lp_u16));
                fw_ports.push(lp_u16);
            }
        }

        if targets.is_empty() {
            return Ok(BatchSummary {
                succeeded: 0,
                failed: Vec::new(),
            });
        }

        let summary = netsh::delete_rules_batch(&targets).await?;
        let _ = tokio::task::spawn_blocking(move || close_firewall_ports(&fw_ports)).await;

        {
            let del_set: HashSet<(String, u16)> = targets.into_iter().collect();
            let mut guard = self.policy_store.write().await;
            let prev_len = guard.managed.rules.len();
            guard
                .managed
                .rules
                .retain(|m| !del_set.contains(&(m.listen_addr.clone(), m.listen_port)));
            if guard.managed.rules.len() != prev_len {
                let _ = guard.save_managed();
            }
        }

        self.refresh_sources().await;
        let _ = app.emit("services-updated", ());
        Ok(summary)
    }

    pub async fn cleanup_on_exit(&self) {
        self.quitting.store(true, Ordering::SeqCst);
        self.bridge.stop_all().await;

        let cleanup = {
            let guard = self.policy_store.read().await;
            guard.data.settings.cleanup_auto_on_exit
        };
        if cleanup {
            let (targets, keep_pinned): (Vec<(String, u16)>, HashSet<(String, u16)>) = {
                let guard = self.policy_store.read().await;
                let prk: HashSet<(String, u16)> = guard
                    .data
                    .pinned_rules
                    .iter()
                    .map(|r| (r.listen_addr.clone(), r.listen_port))
                    .collect();
                let list = guard
                    .managed
                    .rules
                    .iter()
                    .filter(|m| m.transport == RuleTransport::Netsh)
                    .filter(|m| !prk.contains(&(m.listen_addr.clone(), m.listen_port)))
                    .map(|m| (m.listen_addr.clone(), m.listen_port))
                    .collect();
                (list, prk)
            };
            if !targets.is_empty() {
                let _ = netsh::delete_rules_batch(&targets).await;
            }
            let _ = tokio::task::spawn_blocking(|| sync_policy_firewall_rules(&[])).await;
            let mut guard = self.policy_store.write().await;
            guard
                .managed
                .rules
                .retain(|m| keep_pinned.contains(&(m.listen_addr.clone(), m.listen_port)));
            let _ = guard.save_managed();
        }
    }

    pub async fn reclaim_port_after_release(&self, app: &AppHandle, port: u16) {
        let mut latest_snap = None;
        for _ in 0..6 {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let snap = tokio::task::spawn_blocking(collect_win_net_snapshot)
                .await
                .unwrap_or_default();
            let free = snap.is_port_occupied_by_other(port).is_none();
            latest_snap = Some(snap);
            if free {
                break;
            }
        }
        if let Some(snap) = latest_snap.as_ref() {
            *self.cached_win_net.write().await = snap.clone();
        }

        let avoided_records: Vec<ManagedRuleRecord> = {
            let mut guard = self.policy_store.write().await;
            let mut removed = Vec::new();
            guard.managed.rules.retain(|m| {
                if m.avoided_from == Some(port) {
                    removed.push(m.clone());
                    false
                } else {
                    true
                }
            });
            if !removed.is_empty() {
                let _ = guard.save_managed();
            }
            removed
        };

        let mut netsh_deletes = Vec::new();
        for rec in avoided_records {
            match rec.transport {
                RuleTransport::LoopbackBridge => {
                    self.bridge.stop_bridge(rec.listen_port).await;
                }
                RuleTransport::Netsh => {
                    netsh_deletes.push((rec.listen_addr, rec.listen_port));
                }
            }
        }
        if !netsh_deletes.is_empty() {
            let _ = netsh::delete_rules_batch(&netsh_deletes).await;
        }

        if let Some(snap) = latest_snap {
            let (rows, _, _) = tokio::task::spawn_blocking(show_all_rules)
                .await
                .unwrap_or_default();
            for (la, lp, ca, cp) in rows {
                let Ok(lp_u16) = lp.parse::<u16>() else {
                    continue;
                };
                let Ok(cp_u16) = cp.parse::<u16>() else {
                    continue;
                };
                if lp_u16 == port && snap.classify_port(&la, port) != WinPortState::Listening {
                    let _ = netsh::upsert_rule(&la, port, &ca, cp_u16).await;
                }
            }
        }

        self.reconcile(app, true).await;
    }

    pub async fn terminate_windows_process(
        &self,
        app: &AppHandle,
        pid: u32,
        reclaim_port: Option<u16>,
    ) -> Result<(), String> {
        let win_snap = self.cached_win_net.read().await.clone();
        tokio::task::spawn_blocking(move || terminate_windows_process(pid, &win_snap))
            .await
            .map_err(|e| e.to_string())??;

        if let Some(port) = reclaim_port {
            self.reclaim_port_after_release(app, port).await;
        } else {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            self.refresh_fast_sources().await;
            let _ = app.emit("services-updated", ());
        }
        Ok(())
    }

    pub async fn stop_windows_service(
        &self,
        app: &AppHandle,
        service_name: String,
        reclaim_port: Option<u16>,
    ) -> Result<(), String> {
        tokio::task::spawn_blocking(move || stop_windows_service(&service_name))
            .await
            .map_err(|e| e.to_string())??;

        if let Some(port) = reclaim_port {
            self.reclaim_port_after_release(app, port).await;
        } else {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            self.refresh_fast_sources().await;
            let _ = app.emit("services-updated", ());
        }
        Ok(())
    }

    pub async fn build_hub_snapshot(&self) -> HubSnapshot {
        let wsl_scan = self.cached_wsl.read().await.clone();
        let containers = self.cached_docker.read().await.clone();
        let win_snap = self.cached_win_net.read().await.clone();
        let netsh_rows = self.cached_netsh.read().await.clone();
        let fw_rules = self.cached_fw.read().await.clone();
        let errors = self.cached_errors.read().await.clone();
        let debug_log = self.cached_debug_log.read().await.clone();
        let bridges = self.bridge.active_bridges().await;
        let pending = self.pending_removals.lock().await.clone();
        let conflicts = self.conflicts.lock().await.clone();

        let (policies, pinned, pinned_rules, settings, managed_rules) = {
            let guard = self.policy_store.read().await;
            (
                guard.data.policies.clone(),
                guard.data.pinned.clone(),
                guard.data.pinned_rules.clone(),
                guard.data.settings.clone(),
                guard.managed.rules.clone(),
            )
        };
        let pinned_rule_keys: HashSet<(String, u16)> = pinned_rules
            .iter()
            .map(|r| (r.listen_addr.clone(), r.listen_port))
            .collect();

        let fw_bitmap = FirewallBitmap::from_rules(&fw_rules);

        let managed_by_netsh_key: HashMap<(String, u16), &ManagedRuleRecord> = managed_rules
            .iter()
            .filter(|m| m.transport == RuleTransport::Netsh)
            .map(|m| ((m.listen_addr.clone(), m.listen_port), m))
            .collect();

        let managed_by_service: HashMap<String, &ManagedRuleRecord> = managed_rules
            .iter()
            .map(|m| (managed_key(&m.distro, m.connect_port), m))
            .collect();

        let live_wsl_ports_set: HashSet<u16> = wsl_scan.sockets.iter().map(|s| s.port).collect();
        let default_wsl_ip = wsl_scan
            .distros
            .iter()
            .find(|d| d.running && d.ip.is_some())
            .and_then(|d| d.ip.clone())
            .unwrap_or_default();
        let mut seen_netsh_keys: HashSet<(String, u16)> = HashSet::with_capacity(netsh_rows.len());
        let mut rules: Vec<PortProxyRule> = Vec::with_capacity(netsh_rows.len() + bridges.len() + pinned_rules.len());

        for (la, lp, ca, cp) in &netsh_rows {
            let lp_u16 = lp.parse::<u16>().unwrap_or(0);
            let cp_u16 = cp.parse::<u16>().unwrap_or(0);
            seen_netsh_keys.insert((la.clone(), lp_u16));
            let win_state_enum = win_snap.classify_port(la, lp_u16);
            let (win_state, conflict_pid) = format_win_state(&win_state_enum);
            let win_open = win_state_enum == WinPortState::Listening;
            let firewall_open = fw_bitmap.is_open(lp_u16);
            let wsl_running = live_wsl_ports_set.contains(&cp_u16);
            let in_excluded_range = win_snap.is_in_excluded_range(lp_u16);

            let docker_matches = find_docker_matches(&containers, cp_u16);

            let managed_rec = managed_by_netsh_key.get(&(la.clone(), lp_u16)).copied();
            let (source, policy_id, wsl_bind, avoided_from, pending_remove_in_secs) =
                match managed_rec {
                    Some(m) => {
                        let key = managed_key(&m.distro, m.connect_port);
                        let rem = pending.get(&key).map(|(at, grace)| {
                            grace.saturating_sub(at.elapsed().as_secs())
                        });
                        (
                            RuleSource::Auto,
                            Some(m.policy_id.clone()),
                            match m.wsl_bind {
                                WslBindScope::Any => "any",
                                WslBindScope::Loopback => "loopback",
                            }
                            .to_string(),
                            m.avoided_from,
                            rem,
                        )
                    }
                    None => {
                        let rem = pending
                            .get(&idle_key(la, lp_u16))
                            .map(|(at, grace)| grace.saturating_sub(at.elapsed().as_secs()));
                        (RuleSource::Manual, None, "any".to_string(), None, rem)
                    }
                };

            let conflict_process = conflict_pid.and_then(|pid| win_snap.process_display_label(pid));
            let avoided_by_pid =
                avoided_from.and_then(|orig| win_snap.is_port_occupied_by_other(orig));
            let avoided_by_process =
                avoided_by_pid.and_then(|pid| win_snap.process_display_label(pid));
            let avoided_reason = avoided_from.map(|orig| compute_avoided_reason(&win_snap, orig));

            rules.push(PortProxyRule {
                listen_addr: la.clone(),
                listen_port: lp.clone(),
                connect_addr: ca.clone(),
                connect_port: cp.clone(),
                win_open,
                firewall_open,
                wsl_running,
                docker_matches,
                source,
                policy_id,
                transport: RuleTransport::Netsh,
                wsl_bind,
                win_state: win_state.to_string(),
                conflict_pid,
                conflict_process,
                in_excluded_range,
                avoided_from,
                avoided_by_pid,
                avoided_by_process,
                avoided_reason,
                pending_remove_in_secs,
                pinned: pinned_rule_keys.contains(&(la.clone(), lp_u16)),
            });
        }

        for pr in &pinned_rules {
            if seen_netsh_keys.contains(&(pr.listen_addr.clone(), pr.listen_port)) {
                continue;
            }
            let firewall_open = pr.allow_lan || fw_bitmap.is_open(pr.listen_port);
            let wsl_running = live_wsl_ports_set.contains(&pr.connect_port);
            let conflict_pid = win_snap.is_port_occupied_by_other(pr.listen_port);
            let conflict_process =
                conflict_pid.and_then(|pid| win_snap.process_display_label(pid));
            rules.push(PortProxyRule {
                listen_addr: pr.listen_addr.clone(),
                listen_port: pr.listen_port.to_string(),
                connect_addr: default_wsl_ip.clone(),
                connect_port: pr.connect_port.to_string(),
                win_open: false,
                firewall_open,
                wsl_running,
                docker_matches: find_docker_matches(&containers, pr.connect_port),
                source: RuleSource::Manual,
                policy_id: None,
                transport: RuleTransport::Netsh,
                wsl_bind: "any".to_string(),
                win_state: if conflict_pid.is_some() {
                    "port_conflict".to_string()
                } else {
                    "closed".to_string()
                },
                conflict_pid,
                conflict_process,
                in_excluded_range: win_snap.is_in_excluded_range(pr.listen_port),
                avoided_from: None,
                avoided_by_pid: None,
                avoided_by_process: None,
                avoided_reason: None,
                pending_remove_in_secs: None,
                pinned: true,
            });
        }

        for b in &bridges {
            let managed_rec = managed_rules.iter().find(|m| {
                m.transport == RuleTransport::LoopbackBridge && m.listen_port == b.listen_port
            });
            let (policy_id, avoided_from, pending_remove_in_secs) = match managed_rec {
                Some(m) => {
                    let key = managed_key(&m.distro, m.connect_port);
                    let rem = pending
                        .get(&key)
                        .map(|(at, grace)| grace.saturating_sub(at.elapsed().as_secs()));
                    (Some(m.policy_id.clone()), m.avoided_from, rem)
                }
                None => (None, None, None),
            };
            let avoided_by_pid =
                avoided_from.and_then(|orig| win_snap.is_port_occupied_by_other(orig));
            let avoided_by_process =
                avoided_by_pid.and_then(|pid| win_snap.process_display_label(pid));
            let avoided_reason = avoided_from.map(|orig| compute_avoided_reason(&win_snap, orig));
            rules.push(PortProxyRule {
                listen_addr: b.bound_ips.first().cloned().unwrap_or_else(|| "LAN".into()),
                listen_port: b.listen_port.to_string(),
                connect_addr: "127.0.0.1".to_string(),
                connect_port: b.target_port.to_string(),
                win_open: true,
                firewall_open: fw_bitmap.is_open(b.listen_port),
                wsl_running: live_wsl_ports_set.contains(&b.target_port),
                docker_matches: find_docker_matches(&containers, b.target_port),
                source: RuleSource::Auto,
                policy_id,
                transport: RuleTransport::LoopbackBridge,
                wsl_bind: "loopback".to_string(),
                win_state: "listening".to_string(),
                conflict_pid: None,
                conflict_process: None,
                in_excluded_range: win_snap.is_in_excluded_range(b.listen_port),
                avoided_from,
                avoided_by_pid,
                avoided_by_process,
                avoided_reason,
                pending_remove_in_secs,
                pinned: false,
            });
        }

        let mut services: Vec<DiscoveredService> = Vec::new();
        let mut seen_service_keys = HashSet::new();

        for sock in &wsl_scan.sockets {
            let key = managed_key(&sock.distro, sock.port);
            seen_service_keys.insert(key.clone());

            let dm = find_docker_matches(&containers, sock.port);
            let docker_container = dm.first().map(|d| d.name.clone());
            let docker_project = dm.iter().find_map(|d| d.compose_project.clone());

            let pin = pinned.iter().find(|p| {
                p.distro.eq_ignore_ascii_case(&sock.distro) && p.connect_port == sock.port
            });

            let managed_rec = managed_by_service.get(&key).copied();
            let manual_rule = netsh_rows.iter().find(|(la, lp, _, cp)| {
                let lp_u16 = lp.parse::<u16>().unwrap_or(0);
                let cp_u16 = cp.parse::<u16>().unwrap_or(0);
                cp_u16 == sock.port && !managed_by_netsh_key.contains_key(&(la.clone(), lp_u16))
            });

            let semantic_label = match (&sock.framework, &sock.project_dir, &sock.process_name) {
                (Some(fw), Some(dir), _) => Some(format!("{fw} · {dir}")),
                (Some(fw), None, _) => Some(fw.clone()),
                (None, Some(dir), Some(proc_name)) => Some(format!("{proc_name} · {dir}")),
                (None, None, Some(proc_name)) => Some(proc_name.clone()),
                _ => None,
            };

            let service_name = pin
                .filter(|p| !p.alias.trim().is_empty())
                .map(|p| p.alias.clone())
                .or_else(|| docker_container.clone())
                .or(semantic_label)
                .unwrap_or_else(|| format!("port-{}", sock.port));

            let (listen_addr, listen_port, source, policy_id, transport, avoided_from) =
                if let Some(m) = managed_rec {
                    (
                        m.listen_addr.clone(),
                        Some(m.listen_port),
                        RuleSource::Auto,
                        Some(m.policy_id.clone()),
                        Some(m.transport),
                        m.avoided_from,
                    )
                } else if let Some((la, lp, _, _)) = manual_rule {
                    (
                        la.clone(),
                        lp.parse::<u16>().ok(),
                        RuleSource::Manual,
                        None,
                        Some(RuleTransport::Netsh),
                        None,
                    )
                } else {
                    ("0.0.0.0".to_string(), None, RuleSource::Auto, None, None, None)
                };

            let policy_name = policy_id.as_ref().and_then(|pid| {
                policies
                    .iter()
                    .find(|p| &p.id == pid)
                    .map(|p| p.name.clone())
            });

            let localhost_fwd = win_snap.is_localhost_forwarded(sock.port);
            let visibility = if let Some(lp) = listen_port {
                if transport == Some(RuleTransport::LoopbackBridge) || fw_bitmap.is_open(lp) {
                    ServiceVisibility::Lan
                } else {
                    ServiceVisibility::Local
                }
            } else if sock.bind_scope == WslBindScope::Loopback && localhost_fwd {
                if let Some(p) = pin {
                    if p.visibility == ServiceVisibility::Stopped {
                        ServiceVisibility::Stopped
                    } else {
                        ServiceVisibility::Local
                    }
                } else {
                    ServiceVisibility::Local
                }
            } else {
                ServiceVisibility::Stopped
            };

            let (win_state, conflict_pid, in_excluded_range) = if let Some(c) = conflicts.get(&key) {
                (
                    if c.pid.is_some() {
                        "port_conflict".to_string()
                    } else {
                        "closed".to_string()
                    },
                    c.pid,
                    c.excluded,
                )
            } else if let Some(lp) = listen_port {
                if transport == Some(RuleTransport::LoopbackBridge) {
                    ("listening".to_string(), None, false)
                } else {
                    let st = win_snap.classify_port(&listen_addr, lp);
                    let (s, pid) = format_win_state(&st);
                    (s.to_string(), pid, win_snap.is_in_excluded_range(lp))
                }
            } else {
                (
                    if sock.bind_scope == WslBindScope::Loopback && localhost_fwd {
                        "listening".to_string()
                    } else {
                        "closed".to_string()
                    },
                    None,
                    win_snap.is_in_excluded_range(sock.port),
                )
            };

            let pending_remove_in_secs = pending
                .get(&key)
                .map(|(at, grace)| grace.saturating_sub(at.elapsed().as_secs()));

            let category = classify_service_category(
                sock.framework.as_deref(),
                sock.process_name.as_deref(),
                docker_container.as_deref(),
                sock.port,
            );

            let conflict_process =
                conflict_pid.and_then(|pid| win_snap.process_display_label(pid));
            let avoided_by_pid =
                avoided_from.and_then(|orig| win_snap.is_port_occupied_by_other(orig));
            let avoided_by_process =
                avoided_by_pid.and_then(|pid| win_snap.process_display_label(pid));
            let avoided_reason = avoided_from.map(|orig| compute_avoided_reason(&win_snap, orig));

            services.push(DiscoveredService {
                id: key,
                distro: sock.distro.clone(),
                service_name,
                alias: pin.map(|p| p.alias.clone()).filter(|s| !s.is_empty()),
                process_name: sock.process_name.clone(),
                framework: sock.framework.clone(),
                category,
                project_dir: sock.project_dir.clone(),
                docker_container,
                docker_project,
                connect_addr: sock.wsl_ip.clone(),
                connect_port: sock.port,
                listen_addr,
                listen_port,
                wsl_bind: match sock.bind_scope {
                    WslBindScope::Any => "any".to_string(),
                    WslBindScope::Loopback => "loopback".to_string(),
                },
                wsl_live: true,
                visibility,
                source,
                policy_id,
                policy_name,
                transport,
                win_state,
                conflict_pid,
                conflict_process,
                in_excluded_range,
                avoided_from,
                avoided_by_pid,
                avoided_by_process,
                avoided_reason,
                pinned: pin.is_some(),
                pinned_id: pin.map(|p| p.id.clone()),
                pending_remove_in_secs,
                localhost_forwarded: localhost_fwd,
            });
        }

        // Add pinned offline placeholders
        for pin in &pinned {
            let key = managed_key(&pin.distro, pin.connect_port);
            if seen_service_keys.contains(&key) {
                continue;
            }
            services.push(DiscoveredService {
                id: key,
                distro: pin.distro.clone(),
                service_name: if pin.alias.trim().is_empty() {
                    pin.service_name.clone()
                } else {
                    pin.alias.clone()
                },
                alias: if pin.alias.trim().is_empty() {
                    None
                } else {
                    Some(pin.alias.clone())
                },
                process_name: None,
                framework: None,
                category: classify_service_category(
                    None,
                    None,
                    Some(pin.service_name.as_str()),
                    pin.connect_port,
                ),
                project_dir: None,
                docker_container: None,
                docker_project: None,
                connect_addr: String::new(),
                connect_port: pin.connect_port,
                listen_addr: "0.0.0.0".to_string(),
                listen_port: Some(pin.preferred_listen_port),
                wsl_bind: "any".to_string(),
                wsl_live: false,
                visibility: pin.visibility,
                source: RuleSource::Manual,
                policy_id: None,
                policy_name: None,
                transport: None,
                win_state: "closed".to_string(),
                conflict_pid: None,
                conflict_process: None,
                in_excluded_range: false,
                avoided_from: None,
                avoided_by_pid: None,
                avoided_by_process: None,
                avoided_reason: None,
                pinned: true,
                pinned_id: Some(pin.id.clone()),
                pending_remove_in_secs: None,
                localhost_forwarded: false,
            });
        }

        let mut wsl_wanted_ports: HashMap<u16, Vec<String>> = HashMap::new();
        let mut avoided_ports_set: HashSet<u16> = HashSet::new();
        let push_wanted = |map: &mut HashMap<u16, Vec<String>>, port: u16, label: String| {
            let entry = map.entry(port).or_default();
            if !entry.contains(&label) {
                entry.push(label);
            }
        };

        for svc in &services {
            if let Some(orig) = svc.avoided_from {
                avoided_ports_set.insert(orig);
                push_wanted(
                    &mut wsl_wanted_ports,
                    orig,
                    format!("{} (:{})", svc.service_name, svc.connect_port),
                );
            }
            if svc.wsl_live {
                let label = format!("{} (:{})", svc.service_name, svc.connect_port);
                push_wanted(&mut wsl_wanted_ports, svc.connect_port, label.clone());
                if let Some(lp) = svc.listen_port {
                    if lp != svc.connect_port || svc.win_state == "port_conflict" {
                        push_wanted(&mut wsl_wanted_ports, lp, label);
                    }
                }
            }
        }
        for pin in &pinned {
            if pin.visibility != ServiceVisibility::Stopped {
                let name = if pin.alias.trim().is_empty() {
                    &pin.service_name
                } else {
                    &pin.alias
                };
                push_wanted(
                    &mut wsl_wanted_ports,
                    pin.preferred_listen_port,
                    format!("{name} (:{})", pin.connect_port),
                );
            }
        }
        for rule in &rules {
            if let Some(orig) = rule.avoided_from {
                avoided_ports_set.insert(orig);
                push_wanted(
                    &mut wsl_wanted_ports,
                    orig,
                    format!("Rule :{} → :{}", rule.listen_port, rule.connect_port),
                );
            }
            if rule.win_state == "port_conflict" {
                if let Ok(lp) = rule.listen_port.parse::<u16>() {
                    push_wanted(
                        &mut wsl_wanted_ports,
                        lp,
                        format!("Rule :{} → :{}", rule.listen_port, rule.connect_port),
                    );
                }
            }
        }

        let mut grouped_listeners: BTreeMap<(u16, u32), (BTreeSet<String>, bool, bool)> =
            BTreeMap::new();
        for l in &win_snap.listeners {
            let entry = grouped_listeners
                .entry((l.port, l.pid))
                .or_insert_with(|| (BTreeSet::new(), false, false));
            entry.0.insert(l.addr.to_string());
            entry.1 = true;
        }
        for l in &win_snap.listeners_v6 {
            let entry = grouped_listeners
                .entry((l.port, l.pid))
                .or_insert_with(|| (BTreeSet::new(), false, false));
            entry.0.insert(format!("[{}]", l.addr));
            entry.2 = true;
        }

        let mut win_ports: Vec<WinOccupiedPort> = grouped_listeners
            .into_iter()
            .map(|((port, pid), (addrs, has_ipv4, has_ipv6))| {
                let fallback_info = WinProcessInfo {
                    pid,
                    process_name: if pid == 0 {
                        "System Idle Process".to_string()
                    } else if pid == 4 {
                        "System".to_string()
                    } else {
                        format!("PID {pid}")
                    },
                    exe_path: None,
                    services: Vec::new(),
                    owner_kind: if pid <= 4 {
                        WinPortOwnerKind::System
                    } else {
                        WinPortOwnerKind::Process
                    },
                };
                let info = win_snap.process_info(pid).unwrap_or(&fallback_info);
                let is_other_owner = info.owner_kind != WinPortOwnerKind::SelfForwarder
                    && info.owner_kind != WinPortOwnerKind::WslRelay;
                let conflict_wsl_services = if is_other_owner {
                    wsl_wanted_ports.get(&port).cloned().unwrap_or_default()
                } else {
                    Vec::new()
                };
                let conflicts_with_wsl = !conflict_wsl_services.is_empty();
                let is_avoided_port = is_other_owner && avoided_ports_set.contains(&port);
                let can_terminate = can_terminate_process(info);
                let can_stop_service = info.owner_kind == WinPortOwnerKind::WindowsService
                    && info.services.iter().any(|s| s.can_stop);

                WinOccupiedPort {
                    id: format!("{port}:{pid}"),
                    port,
                    listen_addrs: addrs.into_iter().collect(),
                    has_ipv4,
                    has_ipv6,
                    pid,
                    process_name: info.process_name.clone(),
                    exe_path: info.exe_path.clone(),
                    services: info.services.clone(),
                    owner_kind: info.owner_kind,
                    conflicts_with_wsl,
                    conflict_wsl_services,
                    is_avoided_port,
                    can_terminate,
                    can_stop_service,
                }
            })
            .collect();

        win_ports.sort_by(|a, b| {
            (!a.conflicts_with_wsl, !a.is_avoided_port, a.port, a.pid)
                .cmp(&(!b.conflicts_with_wsl, !b.is_avoided_port, b.port, b.pid))
        });

        let watcher_status = if settings.auto_forward_paused || settings.emergency_stop {
            WatcherStatus::Paused
        } else if wsl_scan.distros.iter().any(|d| d.running) {
            WatcherStatus::Running
        } else {
            WatcherStatus::Sleeping
        };

        let mut wsl_ports: Vec<u16> = live_wsl_ports_set.into_iter().collect();
        wsl_ports.sort_unstable();

        HubSnapshot {
            services,
            rules,
            policies,
            pinned,
            distros: wsl_scan.distros,
            docker_containers: containers,
            settings,
            watcher_status,
            lan_ips: win_snap.lan_ips,
            excluded_ranges: win_snap.excluded_ranges,
            wsl_ports,
            win_ports,
            errors,
            debug_log,
        }
    }
}

fn find_docker_matches(containers: &[DockerContainer], port: u16) -> Vec<DockerMatch> {
    containers
        .iter()
        .flat_map(|c| {
            c.ports.iter().filter_map(|p| {
                if p.host_port == port || p.container_port == Some(port) {
                    Some(DockerMatch {
                        name: c.name.clone(),
                        host_port: p.host_port,
                        container_port: p.container_port,
                        proto: p.proto.clone(),
                        compose_project: c.compose_project.clone(),
                    })
                } else {
                    None
                }
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win_net::WinTcpListener;

    #[test]
    fn reuses_managed_port_only_for_matching_or_avoided_preference() {
        assert!(should_reuse_managed_port(3000, None, 3000));
        assert!(should_reuse_managed_port(13000, Some(3000), 3000));
        assert!(!should_reuse_managed_port(13000, Some(3000), 3001));
        assert!(!should_reuse_managed_port(3000, None, 3001));
    }

    #[test]
    fn checks_port_availability_across_rules_bridges_and_win_net() {
        let netsh_rows = vec![
            (
                "0.0.0.0".to_string(),
                "3000".to_string(),
                "172.28.10.2".to_string(),
                "3000".to_string(),
            ),
            (
                "127.0.0.1".to_string(),
                "4000".to_string(),
                "172.28.10.2".to_string(),
                "4000".to_string(),
            ),
        ];
        let bridges = vec![ActiveBridgeInfo {
            listen_port: 5173,
            target_port: 5173,
            bound_ips: vec!["192.168.1.10".to_string()],
        }];
        let win_snap = WinNetSnapshot {
            listeners: vec![WinTcpListener {
                addr: Ipv4Addr::UNSPECIFIED,
                port: 8080,
                pid: 4242,
            }],
            listeners_v6: Vec::new(),
            iphlpsvc_pid: Some(100),
            self_pid: 200,
            lan_ips: vec!["192.168.1.10".to_string()],
            excluded_ranges: vec![(9000, 9010)],
            processes: HashMap::new(),
        };

        assert!(check_port_availability(
            "0.0.0.0",
            3001,
            None,
            None,
            true,
            &netsh_rows,
            &bridges,
            &win_snap,
        )
        .is_ok());

        assert!(check_port_availability(
            "0.0.0.0",
            3000,
            Some(("0.0.0.0", 3000)),
            None,
            true,
            &netsh_rows,
            &bridges,
            &win_snap,
        )
        .is_ok());

        assert!(check_port_availability(
            "0.0.0.0",
            3000,
            None,
            None,
            true,
            &netsh_rows,
            &bridges,
            &win_snap,
        )
        .is_err());

        assert!(check_port_availability(
            "0.0.0.0",
            5173,
            None,
            None,
            true,
            &netsh_rows,
            &bridges,
            &win_snap,
        )
        .is_err());

        assert!(check_port_availability(
            "LAN",
            5173,
            None,
            Some(5173),
            true,
            &netsh_rows,
            &bridges,
            &win_snap,
        )
        .is_ok());

        assert!(check_port_availability(
            "0.0.0.0",
            8080,
            None,
            None,
            true,
            &netsh_rows,
            &bridges,
            &win_snap,
        )
        .is_err());

        assert!(check_port_availability(
            "0.0.0.0",
            9005,
            None,
            None,
            true,
            &netsh_rows,
            &bridges,
            &win_snap,
        )
        .is_err());

        assert!(check_port_availability(
            "0.0.0.0",
            8080,
            None,
            None,
            false,
            &netsh_rows,
            &bridges,
            &win_snap,
        )
        .is_ok());
    }

    #[test]
    fn computes_avoided_reasons_and_preferred_port_freedom() {
        let win_snap = WinNetSnapshot {
            listeners: vec![WinTcpListener {
                addr: Ipv4Addr::UNSPECIFIED,
                port: 8080,
                pid: 4242,
            }],
            listeners_v6: Vec::new(),
            iphlpsvc_pid: Some(100),
            self_pid: 200,
            lan_ips: Vec::new(),
            excluded_ranges: vec![(5000, 5099)],
            processes: HashMap::new(),
        };

        assert_eq!(compute_avoided_reason(&win_snap, 5050), "excluded_range");
        assert_eq!(compute_avoided_reason(&win_snap, 8080), "occupied");
        assert_eq!(compute_avoided_reason(&win_snap, 3000), "reserved_by_rule");

        let reserved: HashSet<u16> = [3001].into_iter().collect();
        assert!(is_preferred_port_free(&win_snap, 3000, &reserved));
        assert!(!is_preferred_port_free(&win_snap, 3001, &reserved));
        assert!(!is_preferred_port_free(&win_snap, 5050, &reserved));
        assert!(!is_preferred_port_free(&win_snap, 8080, &reserved));
    }
}
