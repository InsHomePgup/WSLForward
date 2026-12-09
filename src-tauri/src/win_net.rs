use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WinServiceInfo {
    pub name: String,
    pub display_name: String,
    pub can_stop: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WinPortOwnerKind {
    SelfForwarder,
    WslRelay,
    WindowsService,
    System,
    Process,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WinProcessInfo {
    pub pid: u32,
    pub process_name: String,
    pub exe_path: Option<String>,
    pub services: Vec<WinServiceInfo>,
    pub owner_kind: WinPortOwnerKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinTcpListener {
    pub addr: Ipv4Addr,
    pub port: u16,
    pub pid: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinTcp6Listener {
    pub addr: Ipv6Addr,
    pub port: u16,
    pub pid: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WinPortState {
    Listening,
    PortConflict { pid: u32 },
    Closed,
}

#[derive(Clone, Debug, Default)]
pub struct WinNetSnapshot {
    pub listeners: Vec<WinTcpListener>,
    pub listeners_v6: Vec<WinTcp6Listener>,
    pub iphlpsvc_pid: Option<u32>,
    pub self_pid: u32,
    pub lan_ips: Vec<String>,
    pub excluded_ranges: Vec<(u16, u16)>,
    pub processes: HashMap<u32, WinProcessInfo>,
}

pub fn is_critical_service_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "iphlpsvc"
            | "rpcss"
            | "dcomlaunch"
            | "lsm"
            | "eventlog"
            | "bfe"
            | "mpssvc"
            | "dhcp"
            | "dnscache"
            | "lanmanserver"
            | "lanmanworkstation"
            | "netman"
            | "nsi"
            | "winnat"
            | "hns"
            | "vmcompute"
            | "wslservice"
            | "lxssmanager"
            | "windefend"
            | "samss"
            | "cryptsvc"
            | "plugplay"
            | "power"
            | "profsvc"
            | "schedule"
            | "sens"
            | "winmgmt"
            | "wuauserv"
            | "nlasvc"
            | "netprofm"
            | "gpsvc"
            | "userprofsvc"
            | "brokerinfrastructure"
            | "systemeventsbroker"
            | "timebrokersvc"
            | "cryptographic services"
    )
}

pub fn is_protected_process_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "system"
            | "system idle process"
            | "smss.exe"
            | "csrss.exe"
            | "wininit.exe"
            | "services.exe"
            | "lsass.exe"
            | "svchost.exe"
            | "winlogon.exe"
            | "dwm.exe"
            | "explorer.exe"
            | "taskmgr.exe"
            | "wslservice.exe"
            | "wslrelay.exe"
            | "wslhost.exe"
            | "vmmem"
            | "vmmemwsl"
            | "registry"
            | "memory compression"
            | "fontdrvhost.exe"
    )
}

pub fn can_terminate_process(info: &WinProcessInfo) -> bool {
    info.pid > 4
        && info.owner_kind == WinPortOwnerKind::Process
        && !is_protected_process_name(&info.process_name)
}

impl WinNetSnapshot {
    pub fn is_wsl_relay(&self, pid: u32) -> bool {
        self.processes
            .get(&pid)
            .map(|p| p.owner_kind == WinPortOwnerKind::WslRelay)
            .unwrap_or(false)
    }

    pub fn process_info(&self, pid: u32) -> Option<&WinProcessInfo> {
        self.processes.get(&pid)
    }

    pub fn process_display_label(&self, pid: u32) -> Option<String> {
        let info = self.processes.get(&pid)?;
        if let Some(svc) = info.services.first() {
            if !info.process_name.is_empty() && !info.process_name.eq_ignore_ascii_case(&svc.name) {
                return Some(format!("{} ({})", svc.name, info.process_name));
            }
            return Some(svc.name.clone());
        }
        if !info.process_name.is_empty() {
            return Some(info.process_name.clone());
        }
        None
    }

    pub fn classify_port(&self, listen_addr: &str, port: u16) -> WinPortState {
        let target_ip: Option<Ipv4Addr> = if listen_addr == "*" || listen_addr == "0.0.0.0" {
            None
        } else {
            listen_addr.parse().ok()
        };

        let mut conflict_pid = None;
        for l in &self.listeners {
            if l.port != port {
                continue;
            }
            let addr_matches = match target_ip {
                None => l.addr == Ipv4Addr::UNSPECIFIED || !l.addr.is_loopback(),
                Some(ip) => l.addr == ip || l.addr == Ipv4Addr::UNSPECIFIED,
            };
            if !addr_matches {
                continue;
            }
            let owned_by_forwarder = self.iphlpsvc_pid == Some(l.pid) || l.pid == self.self_pid;
            if owned_by_forwarder {
                return WinPortState::Listening;
            }
            conflict_pid = Some(l.pid);
        }

        match conflict_pid {
            Some(pid) => WinPortState::PortConflict { pid },
            None => WinPortState::Closed,
        }
    }

    pub fn is_in_excluded_range(&self, port: u16) -> bool {
        self.excluded_ranges
            .iter()
            .any(|&(s, e)| port >= s && port <= e)
    }

    pub fn is_localhost_forwarded(&self, port: u16) -> bool {
        self.listeners.iter().any(|l| {
            l.port == port && (l.addr == Ipv4Addr::LOCALHOST || l.addr == Ipv4Addr::UNSPECIFIED)
        })
    }

    pub fn is_port_occupied_by_other(&self, port: u16) -> Option<u32> {
        self.listeners
            .iter()
            .find(|l| {
                l.port == port
                    && self.iphlpsvc_pid != Some(l.pid)
                    && l.pid != self.self_pid
                    && !(l.addr.is_loopback() && self.is_wsl_relay(l.pid))
            })
            .map(|l| l.pid)
    }

    pub fn is_port_occupied_by_other_detail(&self, port: u16) -> Option<(u32, Option<String>)> {
        let pid = self.is_port_occupied_by_other(port)?;
        Some((pid, self.process_display_label(pid)))
    }

    pub fn find_free_port(&self, preferred: u16, reserved: &HashSet<u16>) -> Option<u16> {
        let can_use_preferred = |p: u16| -> bool {
            p > 0
                && !reserved.contains(&p)
                && !self.is_in_excluded_range(p)
                && self.is_port_occupied_by_other(p).is_none()
        };
        let can_use_fallback = |p: u16| -> bool {
            p > 0
                && !reserved.contains(&p)
                && !self.is_in_excluded_range(p)
                && !self.listeners.iter().any(|l| l.port == p)
        };

        if can_use_preferred(preferred) {
            return Some(preferred);
        }
        if let Some(shifted) = preferred.checked_add(10_000) {
            if can_use_fallback(shifted) {
                return Some(shifted);
            }
        }
        for p in preferred.saturating_add(1)..=u16::MAX {
            if can_use_fallback(p) {
                return Some(p);
            }
        }
        for p in 10_000..preferred {
            if can_use_fallback(p) {
                return Some(p);
            }
        }
        None
    }
}

pub fn parse_excluded_port_ranges(raw: &str) -> Vec<(u16, u16)> {
    let mut ranges = Vec::new();
    let mut seen_header = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("---") {
            seen_header = true;
            continue;
        }
        if !seen_header {
            continue;
        }
        let nums: Vec<u16> = trimmed
            .split_whitespace()
            .filter_map(|tok| tok.parse::<u16>().ok())
            .collect();
        if nums.len() >= 2 && nums[0] > 0 && nums[1] >= nums[0] {
            ranges.push((nums[0], nums[1]));
        }
    }
    ranges
}

pub fn collect_win_net_snapshot() -> WinNetSnapshot {
    let excluded_raw = crate::proc_exec::exec(&[
        "netsh",
        "int",
        "ipv4",
        "show",
        "excludedportrange",
        "protocol=tcp",
    ])
    .unwrap_or_default();
    let excluded_ranges = parse_excluded_port_ranges(&excluded_raw);

    #[cfg(target_os = "windows")]
    {
        let listeners = win_impl::query_tcp_listeners();
        let listeners_v6 = win_impl::query_tcp6_listeners();
        let iphlpsvc_pid = win_impl::query_iphlpsvc_pid();
        let self_pid = std::process::id();
        let lan_ips = win_impl::query_lan_ipv4_addrs();

        let mut pids = HashSet::new();
        for l in &listeners {
            pids.insert(l.pid);
        }
        for l in &listeners_v6 {
            pids.insert(l.pid);
        }
        let (processes, iphlpsvc_pid) = win_impl::resolve_processes(&pids, iphlpsvc_pid, self_pid);

        WinNetSnapshot {
            listeners,
            listeners_v6,
            iphlpsvc_pid,
            self_pid,
            lan_ips,
            excluded_ranges,
            processes,
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        WinNetSnapshot {
            listeners: Vec::new(),
            listeners_v6: Vec::new(),
            iphlpsvc_pid: None,
            self_pid: std::process::id(),
            lan_ips: Vec::new(),
            excluded_ranges,
            processes: HashMap::new(),
        }
    }
}

pub fn terminate_windows_process(pid: u32, current_snap: &WinNetSnapshot) -> Result<(), String> {
    if pid <= 4 {
        return Err(format!("Cannot terminate system PID {pid}"));
    }
    if pid == current_snap.self_pid || current_snap.iphlpsvc_pid == Some(pid) {
        return Err(format!("Cannot terminate forwarder PID {pid}"));
    }
    if let Some(info) = current_snap.processes.get(&pid) {
        if !can_terminate_process(info) {
            return Err(format!(
                "Process '{}' (PID {pid}) is protected or hosts a Windows service",
                info.process_name
            ));
        }
    }

    #[cfg(target_os = "windows")]
    {
        win_impl::terminate_process_by_pid(pid)
    }

    #[cfg(not(target_os = "windows"))]
    {
        Err("Only supported on Windows".to_string())
    }
}

pub fn stop_windows_service(service_name: &str) -> Result<(), String> {
    let trimmed = service_name.trim();
    if trimmed.is_empty() {
        return Err("Service name must not be empty".to_string());
    }
    if is_critical_service_name(trimmed) {
        return Err(format!(
            "Service '{trimmed}' is a protected Windows system service"
        ));
    }

    #[cfg(target_os = "windows")]
    {
        win_impl::stop_service_by_name(trimmed)
    }

    #[cfg(not(target_os = "windows"))]
    {
        Err("Only supported on Windows".to_string())
    }
}

#[cfg(target_os = "windows")]
mod win_impl {
    use super::{
        is_critical_service_name, WinPortOwnerKind, WinProcessInfo, WinServiceInfo,
        WinTcp6Listener, WinTcpListener,
    };
    use std::collections::{BTreeSet, HashMap, HashSet};
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::path::Path;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{
        BOOL, CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA, NO_ERROR,
    };
    use windows::Win32::NetworkManagement::IpHelper::{
        GetIpAddrTable, GetTcp6Table2, GetTcpTable2, MIB_IPADDRTABLE, MIB_TCP6TABLE2,
        MIB_TCPTABLE2, MIB_TCP_STATE_LISTEN,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Services::{
        CloseServiceHandle, ControlService, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW,
        OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, SC_ENUM_PROCESS_INFO,
        SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE, SC_STATUS_PROCESS_INFO, SERVICE_ACTIVE,
        SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS, SERVICE_STATUS, SERVICE_STATUS_PROCESS,
        SERVICE_STOP, SERVICE_STOPPED, SERVICE_WIN32,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
        QueryFullProcessImageNameW, TerminateProcess,
    };
    use windows::core::{PCWSTR, PWSTR, w};

    pub fn query_tcp_listeners() -> Vec<WinTcpListener> {
        let mut size: u32 = 0;
        let first = unsafe { GetTcpTable2(None, &mut size, BOOL(0)) };
        if first != ERROR_INSUFFICIENT_BUFFER.0 && first != NO_ERROR.0 {
            return Vec::new();
        }
        if size == 0 {
            return Vec::new();
        }

        let mut buf = vec![0u8; size as usize];
        let ptr = buf.as_mut_ptr() as *mut MIB_TCPTABLE2;
        let status = unsafe { GetTcpTable2(Some(ptr), &mut size, BOOL(0)) };
        if status != NO_ERROR.0 {
            return Vec::new();
        }

        let table = unsafe { &*ptr };
        let count = table.dwNumEntries as usize;
        let rows_ptr = table.table.as_ptr();
        let mut out = Vec::new();

        for i in 0..count {
            let row = unsafe { &*rows_ptr.add(i) };
            if row.dwState != MIB_TCP_STATE_LISTEN.0 as u32 {
                continue;
            }
            let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
            if port == 0 {
                continue;
            }
            let addr = Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes());
            out.push(WinTcpListener {
                addr,
                port,
                pid: row.dwOwningPid,
            });
        }
        out
    }

    pub fn query_tcp6_listeners() -> Vec<WinTcp6Listener> {
        let mut size: u32 = 0;
        let first = unsafe { GetTcp6Table2(std::ptr::null_mut(), &mut size, BOOL(0)) };
        if first != ERROR_INSUFFICIENT_BUFFER.0 && first != NO_ERROR.0 {
            return Vec::new();
        }
        if size == 0 {
            return Vec::new();
        }

        let mut buf = vec![0u8; size as usize];
        let ptr = buf.as_mut_ptr() as *mut MIB_TCP6TABLE2;
        let status = unsafe { GetTcp6Table2(ptr, &mut size, BOOL(0)) };
        if status != NO_ERROR.0 {
            return Vec::new();
        }

        let table = unsafe { &*ptr };
        let count = table.dwNumEntries as usize;
        let rows_ptr = table.table.as_ptr();
        let mut out = Vec::new();

        for i in 0..count {
            let row = unsafe { &*rows_ptr.add(i) };
            if row.State != MIB_TCP_STATE_LISTEN {
                continue;
            }
            let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
            if port == 0 {
                continue;
            }
            let bytes = unsafe { row.LocalAddr.u.Byte };
            let addr = Ipv6Addr::from(bytes);
            out.push(WinTcp6Listener {
                addr,
                port,
                pid: row.dwOwningPid,
            });
        }
        out
    }

    pub fn query_running_services_by_pid() -> HashMap<u32, Vec<WinServiceInfo>> {
        let mut map: HashMap<u32, Vec<WinServiceInfo>> = HashMap::new();
        unsafe {
            let Ok(scm) = OpenSCManagerW(
                PCWSTR::null(),
                PCWSTR::null(),
                SC_MANAGER_ENUMERATE_SERVICE,
            ) else {
                return map;
            };

            let mut bytes_needed: u32 = 0;
            let mut services_returned: u32 = 0;
            let mut resume_handle: u32 = 0;

            let first = EnumServicesStatusExW(
                scm,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                None,
                &mut bytes_needed,
                &mut services_returned,
                Some(&mut resume_handle),
                PCWSTR::null(),
            );
            if let Err(e) = first {
                if e.code() != ERROR_MORE_DATA.into() && e.code() != ERROR_INSUFFICIENT_BUFFER.into()
                {
                    let _ = CloseServiceHandle(scm);
                    return map;
                }
            }
            if bytes_needed == 0 {
                let _ = CloseServiceHandle(scm);
                return map;
            }

            let mut buf = vec![0u8; bytes_needed as usize];
            resume_handle = 0;
            let ok = EnumServicesStatusExW(
                scm,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                Some(&mut buf),
                &mut bytes_needed,
                &mut services_returned,
                Some(&mut resume_handle),
                PCWSTR::null(),
            );
            if ok.is_ok() {
                let ptr = buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW;
                for i in 0..(services_returned as usize) {
                    let entry = &*ptr.add(i);
                    let pid = entry.ServiceStatusProcess.dwProcessId;
                    if pid == 0 {
                        continue;
                    }
                    let name = entry.lpServiceName.to_string().unwrap_or_default();
                    if name.is_empty() {
                        continue;
                    }
                    let display_name = entry
                        .lpDisplayName
                        .to_string()
                        .unwrap_or_else(|_| name.clone());
                    let can_stop = !is_critical_service_name(&name);
                    map.entry(pid).or_default().push(WinServiceInfo {
                        name,
                        display_name,
                        can_stop,
                    });
                }
            }
            let _ = CloseServiceHandle(scm);
        }
        map
    }

    pub fn query_toolhelp_process_names() -> HashMap<u32, String> {
        let mut names = HashMap::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return names;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    if len > 0 {
                        let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                        names.insert(entry.th32ProcessID, name);
                    }
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        names
    }

    pub fn query_process_exe_path(pid: u32) -> Option<String> {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, BOOL(0), pid).ok()?;
            let mut buf = vec![0u16; 1024];
            let mut len = buf.len() as u32;
            let res = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            );
            let _ = CloseHandle(handle);
            res.ok()?;
            if len == 0 {
                return None;
            }
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    pub fn resolve_processes(
        pids: &HashSet<u32>,
        iphlpsvc_pid: Option<u32>,
        self_pid: u32,
    ) -> (HashMap<u32, WinProcessInfo>, Option<u32>) {
        let mut services_by_pid = query_running_services_by_pid();
        let resolved_iphlpsvc_pid = iphlpsvc_pid.or_else(|| {
            services_by_pid
                .iter()
                .find(|(_, svcs)| svcs.iter().any(|s| s.name.eq_ignore_ascii_case("iphlpsvc")))
                .map(|(&pid, _)| pid)
        });
        let toolhelp_names = query_toolhelp_process_names();
        let mut out = HashMap::with_capacity(pids.len());

        for &pid in pids {
            if pid == 0 {
                out.insert(
                    pid,
                    WinProcessInfo {
                        pid,
                        process_name: "System Idle Process".to_string(),
                        exe_path: None,
                        services: Vec::new(),
                        owner_kind: WinPortOwnerKind::System,
                    },
                );
                continue;
            }
            if pid == 4 {
                out.insert(
                    pid,
                    WinProcessInfo {
                        pid,
                        process_name: "System".to_string(),
                        exe_path: None,
                        services: Vec::new(),
                        owner_kind: WinPortOwnerKind::System,
                    },
                );
                continue;
            }

            let exe_path = query_process_exe_path(pid);
            let process_name = exe_path
                .as_deref()
                .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
                .map(|s| s.to_string())
                .or_else(|| toolhelp_names.get(&pid).cloned())
                .unwrap_or_else(|| format!("PID {pid}"));
            let services = services_by_pid.remove(&pid).unwrap_or_default();

            let owner_kind = if pid == self_pid || resolved_iphlpsvc_pid == Some(pid) {
                WinPortOwnerKind::SelfForwarder
            } else if process_name.eq_ignore_ascii_case("wslrelay.exe")
                || process_name.eq_ignore_ascii_case("wslhost.exe")
                || process_name.eq_ignore_ascii_case("wslservice.exe")
            {
                WinPortOwnerKind::WslRelay
            } else if !services.is_empty() {
                WinPortOwnerKind::WindowsService
            } else {
                WinPortOwnerKind::Process
            };

            out.insert(
                pid,
                WinProcessInfo {
                    pid,
                    process_name,
                    exe_path,
                    services,
                    owner_kind,
                },
            );
        }

        (out, resolved_iphlpsvc_pid)
    }

    pub fn terminate_process_by_pid(pid: u32) -> Result<(), String> {
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, BOOL(0), pid)
                .map_err(|e| format!("Failed to open PID {pid}: {e}"))?;
            let res = TerminateProcess(handle, 1);
            let _ = CloseHandle(handle);
            res.map_err(|e| format!("Failed to terminate PID {pid}: {e}"))
        }
    }

    pub fn stop_service_by_name(name: &str) -> Result<(), String> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let scm = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT)
                .map_err(|e| format!("OpenSCManagerW failed: {e}"))?;
            let svc = match OpenServiceW(
                scm,
                PCWSTR(wide.as_ptr()),
                SERVICE_STOP | SERVICE_QUERY_STATUS,
            ) {
                Ok(s) => s,
                Err(e) => {
                    let _ = CloseServiceHandle(scm);
                    return Err(format!("Failed to open service '{name}': {e}"));
                }
            };

            let mut svc_status = SERVICE_STATUS::default();
            if let Err(e) = ControlService(svc, SERVICE_CONTROL_STOP, &mut svc_status) {
                let _ = CloseServiceHandle(svc);
                let _ = CloseServiceHandle(scm);
                return Err(format!("Failed to stop service '{name}': {e}"));
            }

            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stopped = svc_status.dwCurrentState == SERVICE_STOPPED;
            while !stopped && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(150));
                let mut buf = vec![0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
                let mut needed: u32 = 0;
                if QueryServiceStatusEx(svc, SC_STATUS_PROCESS_INFO, Some(&mut buf), &mut needed)
                    .is_ok()
                {
                    let status = &*(buf.as_ptr() as *const SERVICE_STATUS_PROCESS);
                    if status.dwCurrentState == SERVICE_STOPPED {
                        stopped = true;
                        break;
                    }
                } else {
                    break;
                }
            }

            let _ = CloseServiceHandle(svc);
            let _ = CloseServiceHandle(scm);
            if stopped {
                Ok(())
            } else {
                Err(format!(
                    "Stop request sent to '{name}', but service did not stop within 5s"
                ))
            }
        }
    }

    pub fn query_iphlpsvc_pid() -> Option<u32> {
        unsafe {
            let scm = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).ok()?;
            let svc_res = OpenServiceW(scm, w!("iphlpsvc"), SERVICE_QUERY_STATUS);
            let svc = match svc_res {
                Ok(s) => s,
                Err(_) => {
                    let _ = CloseServiceHandle(scm);
                    return None;
                }
            };
            let mut buf = vec![0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
            let mut needed: u32 = 0;
            let ok = QueryServiceStatusEx(svc, SC_STATUS_PROCESS_INFO, Some(&mut buf), &mut needed);
            let _ = CloseServiceHandle(svc);
            let _ = CloseServiceHandle(scm);
            ok.ok()?;
            let status = &*(buf.as_ptr() as *const SERVICE_STATUS_PROCESS);
            if status.dwProcessId > 0 {
                Some(status.dwProcessId)
            } else {
                None
            }
        }
    }

    pub fn query_lan_ipv4_addrs() -> Vec<String> {
        let mut size: u32 = 0;
        let first = unsafe { GetIpAddrTable(None, &mut size, BOOL(0)) };
        if first != ERROR_INSUFFICIENT_BUFFER.0 && first != NO_ERROR.0 {
            return Vec::new();
        }
        if size == 0 {
            return Vec::new();
        }

        let mut buf = vec![0u8; size as usize];
        let ptr = buf.as_mut_ptr() as *mut MIB_IPADDRTABLE;
        let status = unsafe { GetIpAddrTable(Some(ptr), &mut size, BOOL(0)) };
        if status != NO_ERROR.0 {
            return Vec::new();
        }

        let table = unsafe { &*ptr };
        let count = table.dwNumEntries as usize;
        let rows_ptr = table.table.as_ptr();
        let mut ips = BTreeSet::new();

        for i in 0..count {
            let row = unsafe { &*rows_ptr.add(i) };
            let ip = Ipv4Addr::from(row.dwAddr.to_ne_bytes());
            if ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() {
                continue;
            }
            ips.insert(ip.to_string());
        }
        ips.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_english_and_chinese_excluded_port_ranges() {
        let raw_en = "\
Protocol tcp Port Exclusion Ranges

Start Port    End Port
----------    --------
      5000        5099
     50000       50059     *
";
        assert_eq!(parse_excluded_port_ranges(raw_en), vec![(5000, 5099), (50000, 50059)]);

        let raw_zh = "\
协议 tcp 端口排除范围

开始端口    结束端口
----------    --------
      5357        5357
      5400        5499
";
        assert_eq!(parse_excluded_port_ranges(raw_zh), vec![(5357, 5357), (5400, 5499)]);
    }

    #[test]
    fn classifies_listener_vs_conflict_and_avoids_ports() {
        let snap = WinNetSnapshot {
            listeners: vec![
                WinTcpListener {
                    addr: Ipv4Addr::UNSPECIFIED,
                    port: 3000,
                    pid: 9999,
                },
                WinTcpListener {
                    addr: Ipv4Addr::UNSPECIFIED,
                    port: 5000,
                    pid: 100,
                },
            ],
            listeners_v6: Vec::new(),
            iphlpsvc_pid: Some(100),
            self_pid: 200,
            lan_ips: vec!["192.168.1.10".into()],
            excluded_ranges: vec![(13000, 13005)],
            processes: HashMap::new(),
        };

        assert_eq!(snap.classify_port("0.0.0.0", 5000), WinPortState::Listening);
        assert_eq!(
            snap.classify_port("0.0.0.0", 3000),
            WinPortState::PortConflict { pid: 9999 }
        );
        assert_eq!(snap.classify_port("0.0.0.0", 8080), WinPortState::Closed);

        let reserved: HashSet<u16> = [13006].into_iter().collect();
        // 3000 is occupied -> tries 13000 (excluded), scans past 13005 and reserved 13006 -> 3001
        let alt = snap.find_free_port(3000, &reserved).unwrap();
        assert_eq!(alt, 3001);

        // 4000 -> tries 4000 free
        assert_eq!(snap.find_free_port(4000, &reserved), Some(4000));
        // 5000 -> occupied by iphlpsvc, so preferred 5000 is free of external conflicts
        assert_eq!(snap.find_free_port(5000, &reserved), Some(5000));
    }

    #[test]
    fn ignores_wsl_relay_loopback_while_flagging_real_processes() {
        let mut processes = HashMap::new();
        processes.insert(
            700,
            WinProcessInfo {
                pid: 700,
                process_name: "wslrelay.exe".to_string(),
                exe_path: Some("C:\\Windows\\System32\\wslrelay.exe".to_string()),
                services: Vec::new(),
                owner_kind: WinPortOwnerKind::WslRelay,
            },
        );
        processes.insert(
            701,
            WinProcessInfo {
                pid: 701,
                process_name: "wslservice.exe".to_string(),
                exe_path: Some("C:\\Program Files\\WSL\\wslservice.exe".to_string()),
                services: vec![WinServiceInfo {
                    name: "WSLService".to_string(),
                    display_name: "WSL Service".to_string(),
                    can_stop: false,
                }],
                owner_kind: WinPortOwnerKind::WslRelay,
            },
        );
        processes.insert(
            800,
            WinProcessInfo {
                pid: 800,
                process_name: "node.exe".to_string(),
                exe_path: Some("C:\\Program Files\\nodejs\\node.exe".to_string()),
                services: Vec::new(),
                owner_kind: WinPortOwnerKind::Process,
            },
        );
        processes.insert(
            900,
            WinProcessInfo {
                pid: 900,
                process_name: "svchost.exe".to_string(),
                exe_path: Some("C:\\Windows\\System32\\svchost.exe".to_string()),
                services: vec![WinServiceInfo {
                    name: "W3SVC".to_string(),
                    display_name: "World Wide Web Publishing Service".to_string(),
                    can_stop: true,
                }],
                owner_kind: WinPortOwnerKind::WindowsService,
            },
        );

        let snap = WinNetSnapshot {
            listeners: vec![
                WinTcpListener {
                    addr: Ipv4Addr::LOCALHOST,
                    port: 5173,
                    pid: 700,
                },
                WinTcpListener {
                    addr: Ipv4Addr::LOCALHOST,
                    port: 5174,
                    pid: 701,
                },
                WinTcpListener {
                    addr: Ipv4Addr::LOCALHOST,
                    port: 3000,
                    pid: 800,
                },
                WinTcpListener {
                    addr: Ipv4Addr::UNSPECIFIED,
                    port: 80,
                    pid: 900,
                },
            ],
            listeners_v6: Vec::new(),
            iphlpsvc_pid: Some(100),
            self_pid: 200,
            lan_ips: Vec::new(),
            excluded_ranges: Vec::new(),
            processes,
        };

        assert_eq!(snap.is_port_occupied_by_other(5173), None);
        assert_eq!(snap.is_port_occupied_by_other(5174), None);
        assert_eq!(snap.is_port_occupied_by_other(3000), Some(800));
        assert_eq!(
            snap.is_port_occupied_by_other_detail(3000),
            Some((800, Some("node.exe".to_string())))
        );
        assert_eq!(
            snap.is_port_occupied_by_other_detail(80),
            Some((900, Some("W3SVC (svchost.exe)".to_string())))
        );
    }

    #[test]
    fn enforces_protected_process_and_critical_service_guardrails() {
        assert!(is_critical_service_name("iphlpsvc"));
        assert!(is_critical_service_name("WslService"));
        assert!(!is_critical_service_name("W3SVC"));
        assert!(!is_critical_service_name("postgresql-x64-16"));

        assert!(is_protected_process_name("svchost.exe"));
        assert!(is_protected_process_name("wslrelay.exe"));
        assert!(!is_protected_process_name("node.exe"));

        let normal = WinProcessInfo {
            pid: 1234,
            process_name: "node.exe".to_string(),
            exe_path: None,
            services: Vec::new(),
            owner_kind: WinPortOwnerKind::Process,
        };
        assert!(can_terminate_process(&normal));

        let system_proc = WinProcessInfo {
            pid: 4,
            process_name: "System".to_string(),
            exe_path: None,
            services: Vec::new(),
            owner_kind: WinPortOwnerKind::System,
        };
        assert!(!can_terminate_process(&system_proc));

        let svc_proc = WinProcessInfo {
            pid: 555,
            process_name: "mysqld.exe".to_string(),
            exe_path: None,
            services: vec![WinServiceInfo {
                name: "MySQL80".to_string(),
                display_name: "MySQL 8.0".to_string(),
                can_stop: true,
            }],
            owner_kind: WinPortOwnerKind::WindowsService,
        };
        assert!(!can_terminate_process(&svc_proc));
    }
}
