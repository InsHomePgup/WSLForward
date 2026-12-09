export type ServiceVisibility = 'stopped' | 'local' | 'lan'
export type PolicyMatchType = 'port_range' | 'process' | 'docker_project' | 'distro'
export type RuleSource = 'manual' | 'auto'
export type RuleTransport = 'netsh' | 'loopback_bridge'
export type WinPortState = 'listening' | 'port_conflict' | 'closed'
export type AvoidedReason = 'occupied' | 'excluded_range' | 'reserved_by_rule'
export type WatcherStatus = 'running' | 'sleeping' | 'paused'
export type ServiceCategory = 'frontend' | 'docker' | 'backend' | 'database' | 'ai_tools' | 'other'
export type CloseBehavior = 'direct_exit' | 'minimize_to_tray'

export type WinPortOwnerKind = 'self_forwarder' | 'wsl_relay' | 'windows_service' | 'system' | 'process'

export interface WinServiceInfo {
  name: string
  display_name: string
  can_stop: boolean
}

export interface WinOccupiedPort {
  id: string
  port: number
  listen_addrs: string[]
  has_ipv4: boolean
  has_ipv6: boolean
  pid: number
  process_name: string
  exe_path: string | null
  services: WinServiceInfo[]
  owner_kind: WinPortOwnerKind
  conflicts_with_wsl: boolean
  conflict_wsl_services: string[]
  is_avoided_port: boolean
  can_terminate: boolean
  can_stop_service: boolean
}

export interface OccupiedPortDetail {
  port: number
  pid: number
  process_name: string | null
}

export interface DockerMatch {
  name: string
  host_port: number
  container_port: number | null
  proto: string
  compose_project: string | null
}

export interface PortProxyRule {
  listen_addr: string
  listen_port: string
  connect_addr: string
  connect_port: string
  win_open: boolean
  firewall_open: boolean
  wsl_running: boolean
  docker_matches: DockerMatch[]
  source: RuleSource
  policy_id: string | null
  transport: RuleTransport
  wsl_bind: string
  win_state: WinPortState
  conflict_pid: number | null
  conflict_process: string | null
  in_excluded_range: boolean
  avoided_from: number | null
  avoided_by_pid: number | null
  avoided_by_process: string | null
  avoided_reason: AvoidedReason | null
  pending_remove_in_secs: number | null
  pinned: boolean
}

export interface DockerPort {
  host_ip: string
  host_port: number
  container_port: number | null
  proto: string
}

export interface DockerContainer {
  id: string
  name: string
  compose_project: string | null
  ports: DockerPort[]
}

export interface WslDistroInfo {
  name: string
  ip: string | null
  running: boolean
  port_count: number
}

export interface ServiceVisibilityItem {
  distro: string
  connect_port: number
  alias: string | null
  service_name: string | null
}

export interface DiscoveredService {
  id: string
  distro: string
  service_name: string
  alias: string | null
  process_name: string | null
  framework: string | null
  category: ServiceCategory
  project_dir: string | null
  docker_container: string | null
  docker_project: string | null
  connect_addr: string
  connect_port: number
  listen_addr: string
  listen_port: number | null
  wsl_bind: string
  wsl_live: boolean
  visibility: ServiceVisibility
  source: RuleSource
  policy_id: string | null
  policy_name: string | null
  transport: RuleTransport | null
  win_state: WinPortState
  conflict_pid: number | null
  conflict_process: string | null
  in_excluded_range: boolean
  avoided_from: number | null
  avoided_by_pid: number | null
  avoided_by_process: string | null
  avoided_reason: AvoidedReason | null
  pinned: boolean
  pinned_id: string | null
  pending_remove_in_secs: number | null
  localhost_forwarded: boolean
}

export interface AutoForwardPolicy {
  id: string
  name: string
  enabled: boolean
  match_type: PolicyMatchType
  ports: string
  process_patterns: string[]
  docker_projects: string[]
  distros: string[]
  exclude_ports: number[]
  visibility: ServiceVisibility
  include_loopback: boolean
  grace_period_secs: number
  auto_avoid_conflict: boolean
}

export interface PinnedService {
  id: string
  distro: string
  connect_port: number
  preferred_listen_port: number
  alias: string
  service_name: string
  visibility: ServiceVisibility
  auto_avoid_conflict: boolean
}

export interface AppSettings {
  auto_forward_paused: boolean
  emergency_stop: boolean
  minimize_to_tray: boolean
  close_behavior: CloseBehavior
  show_tray_icon: boolean
  launch_at_login_background: boolean
  cleanup_auto_on_exit: boolean
  auto_cleanup_idle_rules: boolean
}

export interface BatchRuleSpec {
  listen_addr: string
  listen_port: number
  connect_addr: string
  connect_port: number
}

export interface DeleteRuleTarget {
  listen_addr: string
  listen_port: number
}

export interface UpdateRulePayload {
  old_listen_addr: string
  old_listen_port: number
  old_transport: RuleTransport
  new_listen_addr: string
  new_listen_port: number
  new_connect_addr: string
  new_connect_port: number
  allow_lan: boolean
}

export interface BatchPreview {
  count: number
  pairs: [number, number][]
  existing_conflicts: number[]
  occupied_ports: [number, number][]
  occupied_details: OccupiedPortDetail[]
  excluded_ports: number[]
}

export interface BatchSummary {
  succeeded: number
  failed: string[]
}

export interface HubSnapshot {
  services: DiscoveredService[]
  rules: PortProxyRule[]
  policies: AutoForwardPolicy[]
  pinned: PinnedService[]
  distros: WslDistroInfo[]
  docker_containers: DockerContainer[]
  settings: AppSettings
  watcher_status: WatcherStatus
  lan_ips: string[]
  excluded_ranges: [number, number][]
  wsl_ports: number[]
  win_ports: WinOccupiedPort[]
  errors: string[]
  debug_log: string[]
}

export interface ConsoleEntry {
  time: string
  level: 'info' | 'error' | 'warn'
  msg: string
}

export interface SyncRuleTarget {
  listen_addr: string
  listen_port: string
  connect_port: string
}

export interface SyncSummary {
  updated: number
  failed: string[]
}

export type CustomPanelId = 'vite' | 'docker' | 'frontend' | 'backend' | 'database' | 'ai_tools'
export type NavTab = 'rules' | 'services' | 'win_ports' | 'policies' | 'console' | 'settings' | `panel:${CustomPanelId}`

export type ToastLevel = 'info' | 'success' | 'warning' | 'error'

export interface SystemFontInfo {
  name: string
  supports_cjk: boolean
}

export interface ToastItem {
  id: number
  message: string
  level: ToastLevel
}

export type ThemeMode = 'auto' | 'light' | 'dark'
