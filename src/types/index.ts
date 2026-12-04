export interface DockerMatch {
  name: string
  host_port: number
  container_port: number | null
  proto: string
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
  ports: DockerPort[]
}

export interface AllData {
  rules: PortProxyRule[]
  wsl_ports: number[]
  docker_containers: DockerContainer[]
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

export type NavTab = 'rules' | 'wsl' | 'docker' | 'console'

export type ToastLevel = 'info' | 'success' | 'warning' | 'error'

export interface ToastItem {
  id: number
  message: string
  level: ToastLevel
}

export type ThemeMode = 'auto' | 'light' | 'dark'
