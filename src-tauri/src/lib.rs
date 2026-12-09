pub mod docker;
pub mod firewall;
pub mod loopback_bridge;
pub mod netsh;
pub mod policy;
pub mod port_spec;
pub mod proc_exec;
pub mod reconciler;
pub mod tray;
pub mod win_net;
pub mod wsl_watcher;

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::process::Command;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use tokio::sync::mpsc;

use crate::firewall::{close_firewall_ports, open_firewall_ports};
use crate::netsh::{BatchSummary, SyncRuleTarget, SyncSummary};
use crate::policy::{AppSettings, AutoForwardPolicy, PinnedRule, PinnedService, ServiceVisibility};
use crate::port_spec::{expand_port_pairs, parse_port_spec, MAX_BATCH_PORTS};
use crate::reconciler::{AppState, HubSnapshot, ServiceVisibilityItem, UpdateRulePayload};
use crate::wsl_watcher::{get_default_wsl_ip, spawn_wsl_watcher};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
use crate::proc_exec::CREATE_NO_WINDOW;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BatchRuleSpec {
    pub listen_addr: String,
    pub listen_port: u16,
    pub connect_addr: String,
    pub connect_port: u16,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DeleteRuleTarget {
    pub listen_addr: String,
    pub listen_port: u16,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct OccupiedPortDetail {
    pub port: u16,
    pub pid: u32,
    pub process_name: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BatchPreview {
    pub count: usize,
    pub pairs: Vec<(u16, u16)>,
    pub existing_conflicts: Vec<u16>,
    pub occupied_ports: Vec<(u16, u32)>,
    pub occupied_details: Vec<OccupiedPortDetail>,
    pub excluded_ports: Vec<u16>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SystemFontInfo {
    pub name: String,
    pub supports_cjk: bool,
}

// ── Tauri commands ───────────────────────────────────────────────────────────

#[tauri::command]
fn is_admin() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::Security::{
            GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        unsafe {
            let mut token = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return false;
            }
            let mut elevation = TOKEN_ELEVATION::default();
            let mut ret_len = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                Some(&mut elevation as *mut _ as *mut core::ffi::c_void),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret_len,
            )
            .is_ok();
            let _ = CloseHandle(token);
            ok && elevation.TokenIsElevated != 0
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[cfg(target_os = "windows")]
fn sync_windows_autostart(enabled: bool) -> Result<(), String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };
    use windows::core::w;

    unsafe {
        let mut hkey = HKEY::default();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if status.is_err() {
            return Err(format!("RegOpenKeyExW failed: {:?}", status));
        }

        let res = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\" --minimized", exe.display());
            let mut utf16: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let byte_len = utf16.len() * 2;
            let bytes = std::slice::from_raw_parts(utf16.as_ptr() as *const u8, byte_len);
            let set_res = RegSetValueExW(hkey, w!("WSLForward"), 0, REG_SZ, Some(bytes));
            let _ = &mut utf16;
            if set_res.is_ok() {
                Ok(())
            } else {
                Err(format!("RegSetValueExW failed: {:?}", set_res))
            }
        } else {
            let del_res = RegDeleteValueW(hkey, w!("WSLForward"));
            if del_res.is_ok() || del_res == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(format!("RegDeleteValueW failed: {:?}", del_res))
            }
        };

        let _ = RegCloseKey(hkey);
        res
    }
}

#[cfg(not(target_os = "windows"))]
fn sync_windows_autostart(_enabled: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "windows")]
fn is_cjk_font_name(name: &str) -> bool {
    if name.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)) {
        return true;
    }
    let lc = name.to_lowercase();
    const NEEDLES: &[&str] = &[
        " cjk",
        " sc",
        " tc",
        "yahei",
        "simsun",
        "simhei",
        "nsimsun",
        "dengxian",
        "fangsong",
        "kaiti",
        "pingfang",
        "sarasa",
        "misans",
        "wenkai",
        "lxgw",
        "source han",
        "harmonyos",
        "heiti",
        "songti",
        "yuanti",
        "noto sans sc",
        "noto serif sc",
        "oppo sans",
        "alibaba",
    ];
    NEEDLES.iter().any(|n| lc.contains(n))
}

#[tauri::command]
async fn list_system_fonts() -> Result<Vec<SystemFontInfo>, String> {
    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(|| {
            use std::collections::BTreeMap;
            use windows::Win32::Foundation::LPARAM;
            use windows::Win32::Graphics::Gdi::{
                CreateCompatibleDC, DeleteDC, EnumFontFamiliesExW, CHINESEBIG5_CHARSET,
                DEFAULT_CHARSET, GB2312_CHARSET, HDC, LOGFONTW, TEXTMETRICW,
            };

            unsafe extern "system" fn enum_font_proc(
                lpelfe: *const LOGFONTW,
                _lpntme: *const TEXTMETRICW,
                _font_type: u32,
                lparam: LPARAM,
            ) -> i32 {
                if lpelfe.is_null() || lparam.0 == 0 {
                    return 1;
                }
                let lf = unsafe { &*lpelfe };
                let len = lf
                    .lfFaceName
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(lf.lfFaceName.len());
                if len == 0 {
                    return 1;
                }
                let name = String::from_utf16_lossy(&lf.lfFaceName[..len]);
                if name.is_empty() || name.starts_with('@') {
                    return 1;
                }
                let cjk = lf.lfCharSet == GB2312_CHARSET
                    || lf.lfCharSet == CHINESEBIG5_CHARSET
                    || is_cjk_font_name(&name);
                let map = unsafe { &mut *(lparam.0 as *mut BTreeMap<String, bool>) };
                *map.entry(name).or_insert(false) |= cjk;
                1
            }

            let mut map: BTreeMap<String, bool> = BTreeMap::new();
            unsafe {
                let hdc = CreateCompatibleDC(HDC::default());
                if !hdc.is_invalid() {
                    let lf = LOGFONTW {
                        lfCharSet: DEFAULT_CHARSET,
                        ..Default::default()
                    };
                    let lparam = LPARAM(&mut map as *mut BTreeMap<String, bool> as isize);
                    let _ = EnumFontFamiliesExW(hdc, &lf, Some(enum_font_proc), lparam, 0);
                    let _ = DeleteDC(hdc);
                }
            }

            Ok(map
                .into_iter()
                .map(|(name, supports_cjk)| SystemFontInfo { name, supports_cjk })
                .collect())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(Vec::new())
    }
}

#[tauri::command]
async fn get_wsl_ip() -> Result<String, String> {
    tokio::task::spawn_blocking(get_default_wsl_ip)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_hub_snapshot(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    refresh_sources: Option<bool>,
    fast_first: Option<bool>,
) -> Result<HubSnapshot, String> {
    if fast_first.unwrap_or(false) {
        state.inner().ensure_fast_snapshot_and_kick_slow(&app).await;
    } else if refresh_sources.unwrap_or(true) {
        state.reconcile(&app, true).await;
    }
    Ok(state.build_hub_snapshot().await)
}

#[tauri::command]
async fn preview_batch_rules(
    state: State<'_, Arc<AppState>>,
    listen_addr: String,
    listen_spec: String,
    connect_spec: String,
    ignore_listen_port: Option<u16>,
) -> Result<BatchPreview, String> {
    let pairs = expand_port_pairs(&listen_spec, &connect_spec, MAX_BATCH_PORTS)?;
    let (netsh_rows, win_snap, bridges) = {
        let rows = state.cached_netsh.read().await.clone();
        let snap = state.cached_win_net.read().await.clone();
        let b = state.bridge.active_bridges().await;
        (rows, snap, b)
    };

    let mut existing_ports: HashSet<u16> = netsh_rows
        .iter()
        .filter(|(la, _, _, _)| la == &listen_addr || la == "*" || listen_addr == "*")
        .filter_map(|(_, lp, _, _)| lp.parse::<u16>().ok())
        .filter(|&p| ignore_listen_port != Some(p))
        .collect();
    for b in bridges {
        if ignore_listen_port != Some(b.listen_port) {
            existing_ports.insert(b.listen_port);
        }
    }

    let mut existing_conflicts = Vec::new();
    let mut occupied_ports = Vec::new();
    let mut occupied_details = Vec::new();
    let mut excluded_ports = Vec::new();

    for &(lp, _) in &pairs {
        if existing_ports.contains(&lp) {
            existing_conflicts.push(lp);
        }
        if let Some(pid) = win_snap.is_port_occupied_by_other(lp) {
            occupied_ports.push((lp, pid));
            occupied_details.push(OccupiedPortDetail {
                port: lp,
                pid,
                process_name: win_snap.process_display_label(pid),
            });
        }
        if win_snap.is_in_excluded_range(lp) {
            excluded_ports.push(lp);
        }
    }

    Ok(BatchPreview {
        count: pairs.len(),
        pairs,
        existing_conflicts,
        occupied_ports,
        occupied_details,
        excluded_ports,
    })
}

#[tauri::command]
async fn add_rules_batch(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    rules: Vec<BatchRuleSpec>,
    allow_lan: bool,
    conflict_mode: Option<String>,
) -> Result<BatchSummary, String> {
    if rules.is_empty() {
        return Ok(BatchSummary {
            succeeded: 0,
            failed: Vec::new(),
        });
    }
    if rules.len() > MAX_BATCH_PORTS {
        return Err(format!(
            "Batch size {} exceeds maximum allowed ({MAX_BATCH_PORTS})",
            rules.len()
        ));
    }

    let mode = conflict_mode.unwrap_or_else(|| "overwrite".to_string());
    let existing_rows = state.cached_netsh.read().await.clone();
    let win_snap = state.cached_win_net.read().await.clone();
    let existing_keys: HashSet<(String, u16)> = existing_rows
        .iter()
        .filter_map(|(la, lp, _, _)| Some((la.clone(), lp.parse::<u16>().ok()?)))
        .collect();
    let mut reserved: HashSet<u16> = existing_keys.iter().map(|(_, p)| *p).collect();

    let mut to_apply: Vec<(String, u16, String, u16)> = Vec::new();
    for r in rules {
        let occupied = win_snap.is_port_occupied_by_other(r.listen_port).is_some()
            || win_snap.is_in_excluded_range(r.listen_port);
        let exists = existing_keys.contains(&(r.listen_addr.clone(), r.listen_port));

        if exists && mode == "skip" {
            continue;
        }
        let chosen_lp = if (exists || occupied) && mode == "avoid" {
            match win_snap.find_free_port(r.listen_port, &reserved) {
                Some(p) => p,
                None => continue,
            }
        } else {
            r.listen_port
        };
        reserved.insert(chosen_lp);
        to_apply.push((r.listen_addr, chosen_lp, r.connect_addr, r.connect_port));
    }

    let summary = netsh::add_rules_batch(&to_apply).await?;
    if allow_lan && summary.succeeded > 0 {
        let ports: Vec<u16> = to_apply.iter().map(|(_, lp, _, _)| *lp).collect();
        tokio::task::spawn_blocking(move || open_firewall_ports(&ports))
            .await
            .map_err(|e| e.to_string())??;
    }

    state.reconcile(&app, true).await;
    Ok(summary)
}

#[tauri::command]
async fn delete_rules_batch(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    targets: Vec<DeleteRuleTarget>,
    close_firewall: Option<bool>,
) -> Result<BatchSummary, String> {
    if targets.is_empty() {
        return Ok(BatchSummary {
            succeeded: 0,
            failed: Vec::new(),
        });
    }
    let pairs: Vec<(String, u16)> = targets
        .iter()
        .map(|t| (t.listen_addr.clone(), t.listen_port))
        .collect();
    let summary = netsh::delete_rules_batch(&pairs).await?;

    if close_firewall.unwrap_or(true) {
        let ports: Vec<u16> = targets.iter().map(|t| t.listen_port).collect();
        let _ = tokio::task::spawn_blocking(move || close_firewall_ports(&ports)).await;
    }

    // Remove any managed or pinned records pointing to deleted rules
    {
        let del_set: HashSet<(String, u16)> = pairs.into_iter().collect();
        let mut guard = state.policy_store.write().await;
        let prev_len = guard.managed.rules.len();
        guard
            .managed
            .rules
            .retain(|m| !del_set.contains(&(m.listen_addr.clone(), m.listen_port)));
        if guard.managed.rules.len() != prev_len {
            let _ = guard.save_managed();
        }
        let prev_pinned = guard.data.pinned_rules.len();
        guard
            .data
            .pinned_rules
            .retain(|r| !del_set.contains(&(r.listen_addr.clone(), r.listen_port)));
        if guard.data.pinned_rules.len() != prev_pinned {
            let _ = guard.save_policies();
        }
    }

    state.reconcile(&app, true).await;
    Ok(summary)
}

#[tauri::command]
async fn add_rule(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    la: String,
    lp: String,
    ca: String,
    cp: String,
) -> Result<(), String> {
    let lp_u16: u16 = lp.trim().parse().map_err(|_| "Invalid listen port")?;
    let cp_u16: u16 = cp.trim().parse().map_err(|_| "Invalid connect port")?;
    let res = netsh::add_rules_batch(&[(la, lp_u16, ca, cp_u16)]).await?;
    if res.succeeded == 0 {
        return Err(res.failed.join("; "));
    }
    state.reconcile(&app, true).await;
    Ok(())
}

#[tauri::command]
async fn delete_rule(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    la: String,
    lp: String,
) -> Result<(), String> {
    let lp_u16: u16 = lp.trim().parse().map_err(|_| "Invalid listen port")?;
    let was_pinned = {
        let mut guard = state.policy_store.write().await;
        let prev = guard.data.pinned_rules.len();
        guard
            .data
            .pinned_rules
            .retain(|r| !(r.listen_addr == la && r.listen_port == lp_u16));
        if guard.data.pinned_rules.len() != prev {
            let _ = guard.save_policies();
            true
        } else {
            false
        }
    };
    let exists_in_netsh = state
        .cached_netsh
        .read()
        .await
        .iter()
        .any(|(rla, rlp, _, _)| rla == &la && rlp.parse::<u16>().ok() == Some(lp_u16));
    if exists_in_netsh || !was_pinned {
        let res = netsh::delete_rules_batch(&[(la.clone(), lp_u16)]).await?;
        if res.succeeded == 0 && !was_pinned {
            return Err(res.failed.join("; "));
        }
    }
    let _ = tokio::task::spawn_blocking(move || close_firewall_ports(&[lp_u16])).await;
    state.reconcile(&app, true).await;
    Ok(())
}

async fn sync_pinned_rules_firewall(state: &Arc<AppState>, ports: &[u16], open: bool) {
    let mut guard = state.policy_store.write().await;
    let mut changed = false;
    for r in &mut guard.data.pinned_rules {
        if ports.contains(&r.listen_port) && r.allow_lan != open {
            r.allow_lan = open;
            changed = true;
        }
    }
    if changed {
        let _ = guard.save_policies();
    }
}

#[tauri::command]
async fn add_firewall_rule(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    port: String,
) -> Result<(), String> {
    let ports = parse_port_spec(&port)?;
    let ports_copy = ports.clone();
    tokio::task::spawn_blocking(move || open_firewall_ports(&ports_copy))
        .await
        .map_err(|e| e.to_string())??;
    sync_pinned_rules_firewall(state.inner(), &ports, true).await;
    state.reconcile(&app, true).await;
    Ok(())
}

#[tauri::command]
async fn remove_firewall_rule(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    port: String,
) -> Result<(), String> {
    let ports = parse_port_spec(&port)?;
    let ports_copy = ports.clone();
    tokio::task::spawn_blocking(move || close_firewall_ports(&ports_copy))
        .await
        .map_err(|e| e.to_string())??;
    sync_pinned_rules_firewall(state.inner(), &ports, false).await;
    state.reconcile(&app, true).await;
    Ok(())
}

#[tauri::command]
async fn toggle_firewall_batch(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    ports: Vec<u16>,
    open: bool,
) -> Result<(), String> {
    let ports_copy = ports.clone();
    tokio::task::spawn_blocking(move || {
        if open {
            open_firewall_ports(&ports_copy)
        } else {
            close_firewall_ports(&ports_copy)
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    sync_pinned_rules_firewall(state.inner(), &ports, open).await;
    state.reconcile(&app, true).await;
    Ok(())
}

#[tauri::command]
async fn forward_port(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    host_port: u16,
    wsl_ip: String,
) -> Result<(), String> {
    let res =
        netsh::add_rules_batch(&[("0.0.0.0".into(), host_port, wsl_ip, host_port)]).await?;
    if res.succeeded == 0 {
        return Err(res.failed.join("; "));
    }
    state.reconcile(&app, true).await;
    Ok(())
}

#[tauri::command]
async fn sync_rules_wsl_ip(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    rules: Vec<SyncRuleTarget>,
    new_ip: String,
) -> Result<SyncSummary, String> {
    let summary = netsh::sync_rules_batch(&rules, &new_ip).await?;
    state.reconcile(&app, true).await;
    Ok(summary)
}

#[tauri::command]
async fn set_service_visibility(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    distro: String,
    connect_port: u16,
    visibility: ServiceVisibility,
    alias: Option<String>,
    service_name: Option<String>,
) -> Result<(), String> {
    state
        .set_service_visibility(&app, distro, connect_port, visibility, alias, service_name)
        .await
}

#[tauri::command]
async fn set_services_visibility_batch(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    items: Vec<ServiceVisibilityItem>,
    visibility: ServiceVisibility,
) -> Result<usize, String> {
    state
        .set_services_visibility_batch(&app, items, visibility)
        .await
}

#[tauri::command]
async fn toggle_pin_rule(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    listen_addr: String,
    listen_port: u16,
    connect_port: u16,
    allow_lan: bool,
) -> Result<bool, String> {
    let pinned_now;
    {
        let mut guard = state.policy_store.write().await;
        if let Some(idx) = guard
            .data
            .pinned_rules
            .iter()
            .position(|r| r.listen_addr == listen_addr && r.listen_port == listen_port)
        {
            guard.data.pinned_rules.remove(idx);
            pinned_now = false;
        } else {
            guard.data.pinned_rules.push(PinnedRule {
                listen_addr,
                listen_port,
                connect_port,
                allow_lan,
            });
            pinned_now = true;
        }
        guard.save_policies()?;
    }
    state.reconcile(&app, false).await;
    Ok(pinned_now)
}

#[tauri::command]
async fn toggle_pin_service(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    distro: String,
    connect_port: u16,
    preferred_listen_port: Option<u16>,
    service_name: String,
    alias: Option<String>,
    visibility: ServiceVisibility,
) -> Result<bool, String> {
    let pinned_now;
    {
        let mut guard = state.policy_store.write().await;
        if let Some(idx) = guard
            .data
            .pinned
            .iter()
            .position(|p| p.distro.eq_ignore_ascii_case(&distro) && p.connect_port == connect_port)
        {
            guard.data.pinned.remove(idx);
            pinned_now = false;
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
                preferred_listen_port: preferred_listen_port.unwrap_or(connect_port),
                alias: alias.unwrap_or_default(),
                service_name,
                visibility,
                auto_avoid_conflict: true,
            });
            pinned_now = true;
        }
        guard.save_policies()?;
    }
    state.reconcile(&app, true).await;
    Ok(pinned_now)
}

#[tauri::command]
async fn update_pinned_alias(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    id: String,
    alias: String,
) -> Result<(), String> {
    {
        let mut guard = state.policy_store.write().await;
        if let Some(p) = guard.data.pinned.iter_mut().find(|p| p.id == id) {
            p.alias = alias.trim().to_string();
            guard.save_policies()?;
        }
    }
    state.reconcile(&app, false).await;
    Ok(())
}

#[tauri::command]
async fn promote_auto_to_manual(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    listen_addr: String,
    listen_port: u16,
) -> Result<(), String> {
    let mut removed_record = None;
    {
        let mut guard = state.policy_store.write().await;
        if let Some(idx) = guard
            .managed
            .rules
            .iter()
            .position(|m| m.listen_addr == listen_addr && m.listen_port == listen_port)
        {
            removed_record = Some(guard.managed.rules.remove(idx));
            guard.save_managed()?;
        }
    }
    if let Some(rec) = removed_record {
        // Ensure a permanent firewall rule exists if it was LAN-exposed by a policy
        if rec.transport == crate::policy::RuleTransport::Netsh {
            let fw_snap = state.cached_fw.read().await.clone();
            let bm = crate::firewall::FirewallBitmap::from_rules(&fw_snap);
            if bm.is_open(rec.listen_port) {
                let p = rec.listen_port;
                let _ = tokio::task::spawn_blocking(move || open_firewall_ports(&[p])).await;
            }
        }
    }
    state.reconcile(&app, true).await;
    Ok(())
}

#[tauri::command]
async fn update_rule(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    payload: UpdateRulePayload,
) -> Result<(), String> {
    state.update_rule(&app, payload).await
}

#[tauri::command]
async fn update_service_listen_port(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    distro: String,
    connect_port: u16,
    new_listen_port: u16,
    alias: Option<String>,
    service_name: Option<String>,
) -> Result<(), String> {
    state
        .update_service_listen_port(
            &app,
            distro,
            connect_port,
            new_listen_port,
            alias,
            service_name,
        )
        .await
}

#[tauri::command]
async fn save_policy(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    policy: AutoForwardPolicy,
) -> Result<(), String> {
    if policy.match_type == crate::policy::PolicyMatchType::PortRange {
        let ports = parse_port_spec(&policy.ports)?;
        if ports.len() > MAX_BATCH_PORTS * 4 {
            return Err("Policy port range is too large".to_string());
        }
    }
    {
        let mut guard = state.policy_store.write().await;
        if let Some(existing) = guard.data.policies.iter_mut().find(|p| p.id == policy.id) {
            *existing = policy;
        } else {
            guard.data.policies.push(policy);
        }
        guard.save_policies()?;
    }
    state.reconcile(&app, true).await;
    Ok(())
}

#[tauri::command]
async fn delete_policy(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    id: String,
    cleanup_rules: bool,
) -> Result<(), String> {
    let mut targets_to_delete = Vec::new();
    let mut bridges_to_stop = Vec::new();
    {
        let mut guard = state.policy_store.write().await;
        guard.data.policies.retain(|p| p.id != id);
        if cleanup_rules {
            let mut kept = Vec::new();
            for m in guard.managed.rules.drain(..) {
                if m.policy_id == id {
                    match m.transport {
                        crate::policy::RuleTransport::Netsh => {
                            targets_to_delete.push((m.listen_addr, m.listen_port));
                        }
                        crate::policy::RuleTransport::LoopbackBridge => {
                            bridges_to_stop.push(m.listen_port);
                        }
                    }
                } else {
                    kept.push(m);
                }
            }
            guard.managed.rules = kept;
            guard.save_managed()?;
        }
        guard.save_policies()?;
    }

    for p in bridges_to_stop {
        state.bridge.stop_bridge(p).await;
    }
    if !targets_to_delete.is_empty() {
        let _ = netsh::delete_rules_batch(&targets_to_delete).await;
    }
    state.reconcile(&app, true).await;
    Ok(())
}

#[tauri::command]
async fn cleanup_idle_rules(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
) -> Result<BatchSummary, String> {
    state.cleanup_idle_rules(&app).await
}

#[tauri::command]
async fn update_settings(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    settings: AppSettings,
) -> Result<(), String> {
    let autostart_changed = {
        let mut guard = state.policy_store.write().await;
        let prev_autostart = guard.data.settings.launch_at_login_background;
        guard.data.settings = settings.clone();
        guard.save_policies()?;
        prev_autostart != settings.launch_at_login_background
    };
    let tray_visible = settings.close_behavior == crate::policy::CloseBehavior::MinimizeToTray
        && settings.show_tray_icon;
    tray::sync_tray_visibility(&app, state.inner(), tray_visible);
    if autostart_changed {
        let enabled = settings.launch_at_login_background;
        let _ = tokio::task::spawn_blocking(move || sync_windows_autostart(enabled)).await;
    }
    state.reconcile(&app, false).await;
    Ok(())
}

#[tauri::command]
async fn show_main_window_cmd(app: AppHandle) -> Result<(), String> {
    tray::show_main_window(&app);
    Ok(())
}

#[tauri::command]
async fn hide_popover_cmd(app: AppHandle) -> Result<(), String> {
    if let Some(pop) = app.get_webview_window("tray-popover") {
        let _ = pop.hide();
    }
    Ok(())
}

#[tauri::command]
async fn prepare_for_update(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state
        .quitting
        .store(true, std::sync::atomic::Ordering::SeqCst);
    #[cfg(target_os = "windows")]
    release_single_instance_handle();
    state.bridge.stop_all().await;
    Ok(())
}

#[tauri::command]
async fn quit_app(state: State<'_, Arc<AppState>>, app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    release_single_instance_handle();
    state.cleanup_on_exit().await;
    app.exit(0);
    Ok(())
}

#[tauri::command]
async fn terminate_windows_process(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    pid: u32,
    reclaim_port: Option<u16>,
) -> Result<(), String> {
    state
        .terminate_windows_process(&app, pid, reclaim_port)
        .await
}

#[tauri::command]
async fn stop_windows_service(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    service_name: String,
    reclaim_port: Option<u16>,
) -> Result<(), String> {
    state
        .stop_windows_service(&app, service_name, reclaim_port)
        .await
}

#[tauri::command]
async fn restart_as_admin(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    release_single_instance_handle();
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe.to_string_lossy().into_owned().replace('\'', "''");
    let ps_cmd = format!("Start-Process -FilePath '{}' -Verb RunAs", exe_str);
    let mut cmd = Command::new("powershell");
    cmd.args(["-WindowStyle", "Hidden", "-Command", &ps_cmd]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn().map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(())
}

// ── Registry watcher (trailing 350ms debounce) ───────────────────────────────

#[cfg(target_os = "windows")]
fn start_registry_watcher(app: tauri::AppHandle, state: Arc<AppState>) {
    use std::thread;
    use std::time::Duration;
    use tauri::Emitter;
    use windows::Win32::Foundation::{BOOL, CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_NOTIFY,
        REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::core::w;

    thread::spawn(move || {
        let event = match unsafe { CreateEventW(None, BOOL(0), BOOL(0), None) } {
            Ok(h) => h,
            Err(_) => return,
        };

        'outer: loop {
            if state.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            let mut hkey = HKEY::default();
            let opened = unsafe {
                RegOpenKeyExW(
                    HKEY_LOCAL_MACHINE,
                    w!("SYSTEM\\CurrentControlSet\\Services\\PortProxy"),
                    0,
                    KEY_NOTIFY,
                    &mut hkey,
                )
                .is_ok()
            };
            if !opened {
                thread::sleep(Duration::from_secs(2));
                continue;
            }

            loop {
                if state.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                    break 'outer;
                }
                if !unsafe {
                    RegNotifyChangeKeyValue(
                        hkey,
                        BOOL(1),
                        REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME,
                        event,
                        BOOL(1),
                    )
                    .is_ok()
                } {
                    break;
                }

                // Wait for initial change
                loop {
                    if state.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                        break 'outer;
                    }
                    let r = unsafe { WaitForSingleObject(event, 5_000) };
                    if r == WAIT_OBJECT_0 {
                        break;
                    } else if r == WAIT_TIMEOUT {
                        continue;
                    } else {
                        break 'outer;
                    }
                }

                // Trailing 350ms debounce: coalesce burst registry events
                loop {
                    if !unsafe {
                        RegNotifyChangeKeyValue(
                            hkey,
                            BOOL(1),
                            REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME,
                            event,
                            BOOL(1),
                        )
                        .is_ok()
                    } {
                        break;
                    }
                    let r = unsafe { WaitForSingleObject(event, 350) };
                    if r == WAIT_TIMEOUT {
                        break;
                    } else if r != WAIT_OBJECT_0 {
                        break 'outer;
                    }
                }

                if netsh::should_suppress_registry_event() {
                    continue;
                }

                if app.emit("portproxy-changed", ()).is_err() {
                    break 'outer;
                }
            }

            let _ = unsafe { RegCloseKey(hkey) };
            thread::sleep(Duration::from_secs(1));
        }

        let _ = unsafe { CloseHandle(event) };
    });
}

#[cfg(target_os = "windows")]
static WAKE_EVENT_HANDLE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(target_os = "windows")]
fn acquire_or_signal_single_instance(wake_existing: bool) -> bool {
    use windows::Win32::Foundation::{BOOL, CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::Security::{
        InitializeSecurityDescriptor, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        SECURITY_DESCRIPTOR, SetSecurityDescriptorDacl,
    };
    use windows::Win32::System::Threading::{CreateEventW, SetEvent};
    use windows::core::w;
    const SECURITY_DESCRIPTOR_REVISION: u32 = 1;

    unsafe {
        let mut sd = SECURITY_DESCRIPTOR::default();
        let psd = PSECURITY_DESCRIPTOR(&mut sd as *mut _ as *mut core::ffi::c_void);
        let sa_opt = if InitializeSecurityDescriptor(psd, SECURITY_DESCRIPTOR_REVISION).is_ok()
            && SetSecurityDescriptorDacl(psd, BOOL(1), None, BOOL(0)).is_ok()
        {
            Some(SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: psd.0,
                bInheritHandle: BOOL(0),
            })
        } else {
            None
        };

        let sa_ptr = sa_opt.as_ref().map(|sa| sa as *const SECURITY_ATTRIBUTES);
        let Ok(handle) = CreateEventW(
            sa_ptr,
            BOOL(0),
            BOOL(0),
            w!("Local\\WSLForward-WakeMainWindow-v2"),
        ) else {
            return true;
        };

        if GetLastError() == ERROR_ALREADY_EXISTS {
            if wake_existing {
                let _ = SetEvent(handle);
            }
            let _ = CloseHandle(handle);
            return false;
        }

        WAKE_EVENT_HANDLE.store(handle.0 as isize, std::sync::atomic::Ordering::SeqCst);
        true
    }
}

#[cfg(target_os = "windows")]
fn release_single_instance_handle() {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    let raw = WAKE_EVENT_HANDLE.swap(0, std::sync::atomic::Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = CloseHandle(HANDLE(raw as *mut core::ffi::c_void));
        }
    }
}

#[cfg(target_os = "windows")]
fn spawn_wake_listener(app: tauri::AppHandle, state: Arc<AppState>) {
    use std::thread;
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::WaitForSingleObject;

    let raw = WAKE_EVENT_HANDLE.load(std::sync::atomic::Ordering::SeqCst);
    if raw == 0 {
        return;
    }

    thread::spawn(move || {
        let handle = HANDLE(raw as *mut core::ffi::c_void);
        loop {
            if state.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            if WAKE_EVENT_HANDLE.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                break;
            }
            let res = unsafe { WaitForSingleObject(handle, 500) };
            if res == WAIT_OBJECT_0 {
                if state.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let app_c = app.clone();
                let _ = app.run_on_main_thread(move || {
                    tray::show_main_window(&app_c);
                });
            } else if res != WAIT_TIMEOUT {
                break;
            }
        }
    });
}

// ── Entry point ──────────────────────────────────────────────────────────────

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_minimized = std::env::args().any(|a| a == "--minimized");
    #[cfg(target_os = "windows")]
    if !acquire_or_signal_single_instance(!start_minimized) {
        return;
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("wslforward"));
            let state = Arc::new(AppState::new(app_data_dir));
            app.manage(state.clone());

            let tray_visible = {
                let guard = state.policy_store.blocking_read();
                guard.data.settings.close_behavior
                    == crate::policy::CloseBehavior::MinimizeToTray
                    && guard.data.settings.show_tray_icon
            };
            tray::sync_tray_visibility(app.handle(), &state, tray_visible);

            if start_minimized {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
            }

            #[cfg(target_os = "windows")]
            spawn_wake_listener(app.handle().clone(), state.clone());

            #[cfg(target_os = "windows")]
            start_registry_watcher(app.handle().clone(), state.clone());

            let (tx, mut rx) = mpsc::channel::<()>(16);
            spawn_wsl_watcher(tx, state.watcher_paused.clone(), state.quitting.clone());

            let app_handle = app.handle().clone();
            let st_reconcile = state.clone();
            tauri::async_runtime::spawn(async move {
                st_reconcile
                    .ensure_fast_snapshot_and_kick_slow(&app_handle)
                    .await;
                let mut skip_initial = true;
                let mut tick = tokio::time::interval(std::time::Duration::from_secs(5));
                tick.tick().await;
                loop {
                    tokio::select! {
                        biased;
                        msg = rx.recv() => {
                            if msg.is_none() {
                                break;
                            }
                            if st_reconcile.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                                break;
                            }
                            if skip_initial {
                                skip_initial = false;
                                continue;
                            }
                            st_reconcile.reconcile(&app_handle, true).await;
                        }
                        _ = tick.tick() => {
                            skip_initial = false;
                            if st_reconcile.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                                break;
                            }
                            st_reconcile.reconcile(&app_handle, false).await;
                        }
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let Some(state) = window.try_state::<Arc<AppState>>() {
                tray::handle_window_event(window, event, state.inner());
            }
        })
        .invoke_handler(tauri::generate_handler![
            is_admin,
            list_system_fonts,
            get_wsl_ip,
            get_hub_snapshot,
            preview_batch_rules,
            add_rules_batch,
            delete_rules_batch,
            add_rule,
            delete_rule,
            add_firewall_rule,
            remove_firewall_rule,
            toggle_firewall_batch,
            forward_port,
            sync_rules_wsl_ip,
            set_service_visibility,
            set_services_visibility_batch,
            toggle_pin_rule,
            toggle_pin_service,
            update_pinned_alias,
            promote_auto_to_manual,
            update_rule,
            update_service_listen_port,
            save_policy,
            delete_policy,
            cleanup_idle_rules,
            update_settings,
            show_main_window_cmd,
            hide_popover_cmd,
            prepare_for_update,
            quit_app,
            terminate_windows_process,
            stop_windows_service,
            restart_as_admin,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
