use std::collections::HashSet;
use std::net::Ipv4Addr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinTcpListener {
    pub addr: Ipv4Addr,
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
    pub iphlpsvc_pid: Option<u32>,
    pub self_pid: u32,
    pub lan_ips: Vec<String>,
    pub excluded_ranges: Vec<(u16, u16)>,
}

impl WinNetSnapshot {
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
                l.port == port && self.iphlpsvc_pid != Some(l.pid) && l.pid != self.self_pid
            })
            .map(|l| l.pid)
    }

    pub fn find_free_port(&self, preferred: u16, reserved: &HashSet<u16>) -> Option<u16> {
        let can_use = |p: u16| -> bool {
            p > 0
                && !reserved.contains(&p)
                && !self.is_in_excluded_range(p)
                && !self.listeners.iter().any(|l| l.port == p)
        };

        if can_use(preferred) {
            return Some(preferred);
        }
        if let Some(shifted) = preferred.checked_add(10_000) {
            if can_use(shifted) {
                return Some(shifted);
            }
        }
        for p in preferred.saturating_add(1)..=u16::MAX {
            if can_use(p) {
                return Some(p);
            }
        }
        for p in 10_000..preferred {
            if can_use(p) {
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
        WinNetSnapshot {
            listeners: win_impl::query_tcp_listeners(),
            iphlpsvc_pid: win_impl::query_iphlpsvc_pid(),
            self_pid: std::process::id(),
            lan_ips: win_impl::query_lan_ipv4_addrs(),
            excluded_ranges,
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        WinNetSnapshot {
            listeners: Vec::new(),
            iphlpsvc_pid: None,
            self_pid: std::process::id(),
            lan_ips: Vec::new(),
            excluded_ranges,
        }
    }
}

#[cfg(target_os = "windows")]
mod win_impl {
    use super::WinTcpListener;
    use std::collections::BTreeSet;
    use std::net::Ipv4Addr;
    use windows::Win32::Foundation::{BOOL, ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetIpAddrTable, GetTcpTable2, MIB_IPADDRTABLE, MIB_TCPTABLE2, MIB_TCP_STATE_LISTEN,
    };
    use windows::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx,
        SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_STATUS_PROCESS,
    };
    use windows::core::{PCWSTR, w};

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
            iphlpsvc_pid: Some(100),
            self_pid: 200,
            lan_ips: vec!["192.168.1.10".into()],
            excluded_ranges: vec![(13000, 13005)],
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
        // 5000 occupied -> tries 15000 free
        assert_eq!(snap.find_free_port(5000, &reserved), Some(15000));
    }
}
