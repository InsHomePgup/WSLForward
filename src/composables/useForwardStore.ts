import type {
  AppSettings,
  AutoForwardPolicy,
  BatchPreview,
  BatchRuleSpec,
  BatchSummary,
  ConsoleEntry,
  CustomPanelId,
  DeleteRuleTarget,
  DiscoveredService,
  DockerContainer,
  HubSnapshot,
  NavTab,
  PinnedService,
  PortProxyRule,
  ServiceVisibility,
  ServiceVisibilityItem,
  SyncRuleTarget,
  SyncSummary,
  UpdateRulePayload,
  WatcherStatus,
  WinOccupiedPort,
  WslDistroInfo,
} from '../types'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { openUrl } from '@tauri-apps/plugin-opener'
import { computed, ref } from 'vue'
import { createDemoSnapshot, getDemoParam, isDemoMode } from '../demo/mockSnapshot'
import { formatMsg, useI18n } from '../i18n'
import { useToast } from './useToast'

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

export function isViteService(s: DiscoveredService): boolean {
  return (
    s.framework === 'vite'
    || (s.process_name ?? '').toLowerCase().includes('vite')
    || s.service_name.toLowerCase().includes('vite')
  )
}

const VALID_CUSTOM_PANELS = new Set<CustomPanelId>([
  'vite',
  'docker',
  'frontend',
  'backend',
  'database',
  'ai_tools',
])

function loadCustomPanels(): CustomPanelId[] {
  try {
    const raw = localStorage.getItem('wslforward-custom-panels')
    if (!raw)
      return []
    const parsed = JSON.parse(raw)
    if (!Array.isArray(parsed))
      return []
    return parsed.filter((x): x is CustomPanelId => typeof x === 'string' && VALID_CUSTOM_PANELS.has(x as CustomPanelId))
  }
  catch {
    return []
  }
}

const services = ref<DiscoveredService[]>([])
const rules = ref<PortProxyRule[]>([])
const policies = ref<AutoForwardPolicy[]>([])
const pinned = ref<PinnedService[]>([])
const distros = ref<WslDistroInfo[]>([])
const dockerContainers = ref<DockerContainer[]>([])
const settings = ref<AppSettings>({
  auto_forward_paused: false,
  emergency_stop: false,
  minimize_to_tray: false,
  close_behavior: 'direct_exit',
  show_tray_icon: true,
  launch_at_login_background: false,
  cleanup_auto_on_exit: false,
  auto_cleanup_idle_rules: true,
})
const watcherStatus = ref<WatcherStatus>('sleeping')
const lanIps = ref<string[]>([])
const excludedRanges = ref<[number, number][]>([])
const wslPorts = ref<number[]>([])
const winPorts = ref<WinOccupiedPort[]>([])
const dataErrors = ref<string[]>([])
const debugLog = ref<string[]>([])

const wslIp = ref('')
const adminStatus = ref(false)
const lastUpdated = ref('')
const consoleLogs = ref<ConsoleEntry[]>([])
const busyKeys = ref<Set<string>>(new Set())

const activeNav = ref<NavTab>('rules')
const enabledCustomPanels = ref<CustomPanelId[]>(loadCustomPanels())
const rulesSearchQuery = ref('')
const winPortsSearchQuery = ref('')
const winPortsShowExcluded = ref(false)
const winHighlightedExcludedPort = ref<number | null>(null)
const emergencyConfirmOpen = ref(false)

let unlistenPortProxy: (() => void) | null = null
let unlistenServices: (() => void) | null = null
let unlistenConfirmEmergency: (() => void) | null = null
let initialized = false

export function useForwardStore() {
  const { t } = useI18n()
  const { showToast } = useToast()

  function toggleCustomPanel(id: CustomPanelId) {
    const exists = enabledCustomPanels.value.includes(id)
    const next = exists
      ? enabledCustomPanels.value.filter(p => p !== id)
      : [...enabledCustomPanels.value, id]
    enabledCustomPanels.value = next
    localStorage.setItem('wslforward-custom-panels', JSON.stringify(next))
    if (exists && activeNav.value === `panel:${id}`)
      activeNav.value = 'services'
  }

  function clog(msg: string, level: ConsoleEntry['level'] = 'info') {
    consoleLogs.value = [
      ...consoleLogs.value,
      {
        time: new Date().toLocaleTimeString(),
        level,
        msg,
      },
    ]
  }

  function clearLogs() {
    consoleLogs.value = []
  }

  function isBusy(key: string): boolean {
    return busyKeys.value.has(key)
  }

  async function withBusy<T>(key: string, fn: () => Promise<T>): Promise<T | undefined> {
    if (busyKeys.value.has(key))
      return undefined
    busyKeys.value = new Set(busyKeys.value).add(key)
    try {
      return await fn()
    }
    finally {
      const next = new Set(busyKeys.value)
      next.delete(key)
      busyKeys.value = next
    }
  }

  const outdatedRules = computed(() => {
    const ip = wslIp.value.trim()
    if (!ip)
      return []
    return rules.value.filter(r => r.transport === 'netsh' && r.connect_addr !== ip)
  })

  const idleRules = computed(() =>
    rules.value.filter(r => r.transport === 'netsh' && !r.wsl_running && !r.pinned),
  )

  const forwardedConnectPorts = computed(() => {
    const set = new Set<number>()
    for (const r of rules.value) {
      const p = Number(r.connect_port)
      if (p > 0)
        set.add(p)
    }
    return set
  })

  const errorCount = computed(() => consoleLogs.value.filter(l => l.level === 'error').length)

  const winOtherPortsCount = computed(() =>
    winPorts.value.filter(p => p.owner_kind !== 'self_forwarder' && p.owner_kind !== 'wsl_relay').length,
  )

  const winConflictPortsCount = computed(() =>
    winPorts.value.filter(p => p.conflicts_with_wsl).length,
  )

  function applySnapshot(data: HubSnapshot) {
    services.value = data.services
    rules.value = data.rules
    policies.value = data.policies
    pinned.value = data.pinned
    distros.value = data.distros
    dockerContainers.value = data.docker_containers
    settings.value = data.settings
    watcherStatus.value = data.watcher_status
    lanIps.value = data.lan_ips
    excludedRanges.value = data.excluded_ranges
    wslPorts.value = data.wsl_ports
    winPorts.value = data.win_ports ?? []
    dataErrors.value = data.errors
    debugLog.value = data.debug_log

    const detectedIp = data.distros.find(d => d.running && d.ip)?.ip
    if (detectedIp)
      wslIp.value = detectedIp

    lastUpdated.value = new Date().toLocaleTimeString()
  }

  async function detectIp(notify = false) {
    await withBusy('detectIp', async () => {
      clog('Detecting WSL2 IP…')
      if (!isTauriRuntime()) {
        clog('Skipped WSL2 IP detection (browser preview)', 'warn')
        return
      }
      try {
        const ip = await invoke<string>('get_wsl_ip')
        wslIp.value = ip
        clog(`WSL2 IP detected: ${ip}`)
        if (notify)
          showToast(formatMsg(t.value.toastIpDetected, { ip }), 'success')
      }
      catch (e) {
        clog(`WSL2 IP detection failed: ${e}`, 'error')
        showToast(t.value.wslIpFailed, 'warning')
      }
    })
  }

  async function refresh(notify = false, refreshSources = true, fastFirst = false) {
    await withBusy('refresh', async () => {
      if (!isTauriRuntime()) {
        lastUpdated.value = new Date().toLocaleTimeString()
        return
      }
      try {
        const data = await invoke<HubSnapshot>('get_hub_snapshot', { refreshSources, fastFirst })
        applySnapshot(data)
        for (const err of data.errors)
          clog(err, 'error')
        if (refreshSources) {
          for (const line of data.debug_log)
            clog(line)
          clog(`Refresh OK — ${data.services.length} services, ${data.rules.length} rules`)
        }
        if (notify)
          showToast(t.value.toastRefreshed, 'success')
      }
      catch (e) {
        const msg = String(e)
        clog(`Refresh failed: ${msg}`, 'error')
        showToast(`${t.value.refreshFailed}: ${msg}`, 'error')
      }
    })
  }

  async function setServiceVisibility(svc: DiscoveredService, visibility: ServiceVisibility) {
    await withBusy(`vis:${svc.id}`, async () => {
      clog(`Setting ${svc.service_name} (${svc.distro}:${svc.connect_port}) → ${visibility}`)
      try {
        await invoke('set_service_visibility', {
          distro: svc.distro,
          connectPort: svc.connect_port,
          visibility,
          alias: svc.alias,
          serviceName: svc.service_name,
        })
        await refresh(false, false)
      }
      catch (e) {
        const msg = String(e)
        clog(`Visibility update failed: ${msg}`, 'error')
        showToast(msg, 'error')
      }
    })
  }

  async function setServicesVisibilityBatch(items: DiscoveredService[], visibility: ServiceVisibility) {
    if (items.length === 0)
      return
    const actionable = items.filter(svc => svc.visibility !== visibility)
    const skipped = items.length - actionable.length
    if (actionable.length === 0) {
      showToast(formatMsg(t.value.toastBatchAlreadySynced, { n: items.length }), 'info')
      return
    }
    await withBusy('batchVis', async () => {
      clog(`Batch setting ${actionable.length} service(s) → ${visibility} (skipped ${skipped})`)
      try {
        const payload: ServiceVisibilityItem[] = actionable.map(svc => ({
          distro: svc.distro,
          connect_port: svc.connect_port,
          alias: svc.alias,
          service_name: svc.service_name,
        }))
        const updated = await invoke<number>('set_services_visibility_batch', {
          items: payload,
          visibility,
        })
        if (updated === 0) {
          showToast(formatMsg(t.value.toastBatchAlreadySynced, { n: items.length }), 'info')
        }
        else if (skipped > 0) {
          showToast(formatMsg(t.value.toastBatchSkipped, { updated, skipped }), 'success')
        }
        else {
          showToast(formatMsg(t.value.toastBatchVisUpdated, { n: updated }), 'success')
        }
        await refresh(false, false)
      }
      catch (e) {
        const msg = String(e)
        clog(`Batch visibility update failed: ${msg}`, 'error')
        showToast(msg, 'error')
      }
    })
  }

  async function togglePinRule(rule: PortProxyRule) {
    const lp = Number(rule.listen_port)
    const cp = Number(rule.connect_port)
    if (!lp || !cp)
      return
    const key = `pin-rule:${rule.listen_addr}:${rule.listen_port}`
    await withBusy(key, async () => {
      try {
        const pinnedNow = await invoke<boolean>('toggle_pin_rule', {
          listenAddr: rule.listen_addr,
          listenPort: lp,
          connectPort: cp,
          allowLan: rule.firewall_open,
        })
        showToast(formatMsg(pinnedNow ? t.value.toastRulePinned : t.value.toastRuleUnpinned, { port: lp }), pinnedNow ? 'success' : 'info')
        await refresh(false, false)
      }
      catch (e) {
        const msg = String(e)
        clog(`Pin rule toggle failed: ${msg}`, 'error')
        showToast(msg, 'error')
      }
    })
  }

  async function togglePin(svc: DiscoveredService) {
    await withBusy(`pin:${svc.id}`, async () => {
      try {
        await invoke<boolean>('toggle_pin_service', {
          distro: svc.distro,
          connectPort: svc.connect_port,
          preferredListenPort: svc.listen_port ?? svc.connect_port,
          serviceName: svc.service_name,
          alias: svc.alias,
          visibility: svc.visibility,
        })
        await refresh(false, false)
      }
      catch (e) {
        const msg = String(e)
        clog(`Pin toggle failed: ${msg}`, 'error')
        showToast(msg, 'error')
      }
    })
  }

  async function updatePinnedAlias(id: string, alias: string) {
    try {
      await invoke('update_pinned_alias', { id, alias })
      await refresh(false, false)
    }
    catch (e) {
      showToast(String(e), 'error')
    }
  }

  async function promoteAutoToManual(listenAddr: string, listenPort: number) {
    await withBusy(`promote:${listenAddr}:${listenPort}`, async () => {
      try {
        await invoke('promote_auto_to_manual', { listenAddr, listenPort })
        showToast(t.value.promotedToManual, 'success')
        await refresh(false, false)
      }
      catch (e) {
        showToast(String(e), 'error')
      }
    })
  }

  async function previewBatchRules(
    listenAddr: string,
    listenSpec: string,
    connectSpec: string,
    ignoreListenPort?: number,
  ): Promise<BatchPreview | null> {
    if (!isTauriRuntime())
      return null
    try {
      return await invoke<BatchPreview>('preview_batch_rules', {
        listenAddr,
        listenSpec,
        connectSpec,
        ignoreListenPort: ignoreListenPort ?? null,
      })
    }
    catch {
      return null
    }
  }

  async function updateRule(payload: UpdateRulePayload): Promise<string | null> {
    let errResult: string | null = null
    await withBusy('updateRule', async () => {
      clog(`Updating rule ${payload.old_listen_addr}:${payload.old_listen_port} → ${payload.new_listen_addr}:${payload.new_listen_port} → ${payload.new_connect_addr}:${payload.new_connect_port}`)
      if (!isTauriRuntime()) {
        rules.value = rules.value.map((r) => {
          const match = payload.old_transport === 'loopback_bridge'
            ? r.transport === 'loopback_bridge' && Number(r.listen_port) === payload.old_listen_port
            : r.transport === 'netsh' && r.listen_addr === payload.old_listen_addr && Number(r.listen_port) === payload.old_listen_port
          if (!match)
            return r
          return {
            ...r,
            listen_addr: payload.old_transport === 'loopback_bridge'
              ? r.listen_addr
              : payload.new_listen_addr,
            listen_port: String(payload.new_listen_port),
            connect_addr: payload.new_connect_addr,
            connect_port: String(payload.new_connect_port),
            firewall_open: payload.allow_lan,
            avoided_from: null,
          }
        })
        showToast(formatMsg(t.value.toastRuleUpdated, {
          la: payload.new_listen_addr,
          lp: payload.new_listen_port,
          ca: payload.new_connect_addr,
          cp: payload.new_connect_port,
        }), 'success')
        return
      }
      try {
        await invoke('update_rule', { payload })
        showToast(formatMsg(t.value.toastRuleUpdated, {
          la: payload.new_listen_addr,
          lp: payload.new_listen_port,
          ca: payload.new_connect_addr,
          cp: payload.new_connect_port,
        }), 'success')
        await refresh(false, false)
      }
      catch (e) {
        errResult = String(e)
        clog(`Update rule failed: ${errResult}`, 'error')
        showToast(`${t.value.ruleUpdateFailed}: ${errResult}`, 'error')
      }
    })
    return errResult
  }

  async function updateServiceListenPort(svc: DiscoveredService, newListenPort: number): Promise<string | null> {
    let errResult: string | null = null
    await withBusy(`port:${svc.id}`, async () => {
      clog(`Updating listen port for ${svc.service_name} (${svc.distro}:${svc.connect_port}) → :${newListenPort}`)
      if (!isTauriRuntime()) {
        const oldPort = svc.listen_port ?? svc.connect_port
        services.value = services.value.map(s =>
          s.id === svc.id
            ? { ...s, listen_port: newListenPort, avoided_from: null }
            : s,
        )
        rules.value = rules.value.map(r =>
          Number(r.connect_port) === svc.connect_port && Number(r.listen_port) === oldPort
            ? {
                ...r,
                listen_port: String(newListenPort),
                avoided_from: null,
              }
            : r,
        )
        showToast(formatMsg(t.value.toastPortUpdated, { port: newListenPort }), 'success')
        return
      }
      try {
        await invoke('update_service_listen_port', {
          distro: svc.distro,
          connectPort: svc.connect_port,
          newListenPort,
          alias: svc.alias,
          serviceName: svc.service_name,
        })
        showToast(formatMsg(t.value.toastPortUpdated, { port: newListenPort }), 'success')
        await refresh(false, false)
      }
      catch (e) {
        errResult = String(e)
        clog(`Service listen port update failed: ${errResult}`, 'error')
        showToast(`${t.value.ruleUpdateFailed}: ${errResult}`, 'error')
      }
    })
    return errResult
  }

  async function addRulesBatch(payload: {
    rules: BatchRuleSpec[]
    allowLan: boolean
    conflictMode: 'overwrite' | 'skip' | 'avoid'
  }): Promise<string | null> {
    let errResult: string | null = null
    await withBusy('addRule', async () => {
      clog(`Adding ${payload.rules.length} rule(s) (LAN=${payload.allowLan}, mode=${payload.conflictMode})`)
      try {
        const summary = await invoke<BatchSummary>('add_rules_batch', {
          rules: payload.rules,
          allowLan: payload.allowLan,
          conflictMode: payload.conflictMode,
        })
        if (summary.failed.length > 0) {
          for (const f of summary.failed)
            clog(`Batch add failed: ${f}`, 'error')
          showToast(formatMsg(t.value.toastBatchAdded, { ok: summary.succeeded, fail: summary.failed.length }), 'warning')
        }
        else if (payload.rules.length === 1) {
          const r = payload.rules[0]
          showToast(formatMsg(t.value.toastRuleAdded, {
            la: r.listen_addr,
            lp: r.listen_port,
            ca: r.connect_addr,
            cp: r.connect_port,
          }), 'success')
        }
        else {
          showToast(formatMsg(t.value.toastBatchAdded, { ok: summary.succeeded, fail: 0 }), 'success')
        }
        await refresh(false, false)
      }
      catch (e) {
        errResult = String(e)
        clog(`Add rules failed: ${errResult}`, 'error')
        showToast(`${t.value.addFailed}: ${errResult}`, 'error')
      }
    })
    return errResult
  }

  async function deleteRule(rule: PortProxyRule) {
    const key = `delete:${rule.listen_addr}:${rule.listen_port}`
    await withBusy(key, async () => {
      clog(`Deleting rule: ${rule.listen_addr}:${rule.listen_port}`)
      try {
        await invoke('delete_rule', { la: rule.listen_addr, lp: rule.listen_port })
        showToast(formatMsg(t.value.toastRuleDeleted, { la: rule.listen_addr, lp: rule.listen_port }), 'success')
        await refresh(false, false)
      }
      catch (e) {
        const msg = String(e)
        clog(`Delete failed: ${msg}`, 'error')
        showToast(`${t.value.deleteFailed}: ${msg}`, 'error')
      }
    })
  }

  async function deleteRules(targetRules: PortProxyRule[]) {
    if (targetRules.length === 0)
      return
    await withBusy('deleteSelected', async () => {
      const targets: DeleteRuleTarget[] = targetRules
        .filter(r => r.transport === 'netsh')
        .map(r => ({
          listen_addr: r.listen_addr,
          listen_port: Number(r.listen_port),
        }))
      if (targets.length === 0)
        return
      clog(`Batch deleting ${targets.length} rule(s)…`)
      try {
        const summary = await invoke<BatchSummary>('delete_rules_batch', {
          targets,
          closeFirewall: true,
        })
        if (summary.succeeded > 0)
          showToast(formatMsg(t.value.toastRulesDeleted, { n: summary.succeeded }), 'success')
        if (summary.failed.length > 0) {
          for (const f of summary.failed)
            clog(`Delete failed: ${f}`, 'error')
        }
        await refresh(false, false)
      }
      catch (e) {
        const msg = String(e)
        clog(`Delete batch failed: ${msg}`, 'error')
        showToast(`${t.value.deleteFailed}: ${msg}`, 'error')
      }
    })
  }

  async function toggleFirewall(rule: PortProxyRule) {
    const opening = !rule.firewall_open
    const port = Number(rule.listen_port)
    await withBusy(`firewall:${rule.listen_port}`, async () => {
      clog(`${opening ? 'Opening' : 'Closing'} LAN access for port ${port}`)
      try {
        await invoke('toggle_firewall_batch', {
          ports: [port],
          open: opening,
        })
        showToast(
          formatMsg(opening ? t.value.toastLanOpened : t.value.toastLanClosed, { port }),
          'success',
        )
        await refresh(false, false)
      }
      catch (e) {
        const msg = String(e)
        clog(`Firewall toggle failed: ${msg}`, 'error')
        showToast(`${t.value.firewallFailed}: ${msg}`, 'error')
      }
    })
  }

  async function toggleFirewallBatch(ports: number[], open: boolean, busyKey = 'firewallBatch') {
    if (ports.length === 0)
      return
    await withBusy(busyKey, async () => {
      clog(`${open ? 'Opening' : 'Closing'} LAN access for ${ports.length} port(s)`)
      try {
        await invoke('toggle_firewall_batch', { ports, open })
        const label = ports.length === 1
          ? String(ports[0])
          : `${ports.length}×`
        showToast(formatMsg(open ? t.value.toastLanOpened : t.value.toastLanClosed, { port: label }), 'success')
        await refresh(false, false)
      }
      catch (e) {
        const msg = String(e)
        clog(`Firewall batch toggle failed: ${msg}`, 'error')
        showToast(`${t.value.firewallFailed}: ${msg}`, 'error')
      }
    })
  }

  async function forwardPort(port: number) {
    const ip = wslIp.value.trim()
    if (!ip) {
      showToast(t.value.wslIpNotSet, 'warning')
      return
    }
    await withBusy(`forward:${port}`, async () => {
      try {
        await invoke('forward_port', { hostPort: port, wslIp: ip })
        showToast(formatMsg(t.value.toastPortForwarded, { port, ip }), 'success')
        await refresh(false, false)
      }
      catch (e) {
        showToast(`${t.value.forwardFailed}: ${String(e)}`, 'error')
      }
    })
  }

  async function forwardAllPorts(container: DockerContainer) {
    const ip = wslIp.value.trim()
    if (!ip) {
      showToast(t.value.wslIpNotSet, 'warning')
      return
    }
    const specs: BatchRuleSpec[] = []
    const seen = new Set<number>()
    for (const p of container.ports) {
      if (forwardedConnectPorts.value.has(p.host_port) || seen.has(p.host_port))
        continue
      seen.add(p.host_port)
      specs.push({
        listen_addr: '0.0.0.0',
        listen_port: p.host_port,
        connect_addr: ip,
        connect_port: p.host_port,
      })
    }
    if (specs.length === 0)
      return
    await withBusy(`forwardAll:${container.id}`, async () => {
      try {
        const summary = await invoke<BatchSummary>('add_rules_batch', {
          rules: specs,
          allowLan: false,
          conflictMode: 'skip',
        })
        if (summary.succeeded > 0)
          showToast(formatMsg(t.value.toastPortForwarded, { port: `${summary.succeeded}×`, ip }), 'success')
        await refresh(false, false)
      }
      catch (e) {
        showToast(`${t.value.forwardFailed}: ${String(e)}`, 'error')
      }
    })
  }

  async function syncRulesToWslIp(targetRules?: PortProxyRule[]) {
    const ip = wslIp.value.trim()
    if (!ip) {
      showToast(t.value.wslIpNotSet, 'warning')
      return
    }
    const list = (targetRules ?? outdatedRules.value).filter(r => r.transport === 'netsh')
    if (list.length === 0)
      return

    const busyKey = list.length === 1
      ? `sync:${list[0].listen_addr}:${list[0].listen_port}`
      : 'syncAll'

    await withBusy(busyKey, async () => {
      const targets: SyncRuleTarget[] = list.map(r => ({
        listen_addr: r.listen_addr,
        listen_port: r.listen_port,
        connect_port: r.connect_port,
      }))
      clog(`Syncing ${targets.length} rule(s) to WSL2 IP ${ip}…`)
      try {
        const summary = await invoke<SyncSummary>('sync_rules_wsl_ip', { rules: targets, newIp: ip })
        if (summary.failed.length > 0) {
          showToast(formatMsg(t.value.toastSyncPartial, { ok: summary.updated, fail: summary.failed.length }), 'warning')
        }
        else {
          showToast(formatMsg(t.value.toastSynced, { n: summary.updated, ip }), 'success')
        }
        await refresh(false, false)
      }
      catch (e) {
        showToast(String(e), 'error')
      }
    })
  }

  async function savePolicy(policy: AutoForwardPolicy): Promise<string | null> {
    let errResult: string | null = null
    await withBusy('savePolicy', async () => {
      try {
        await invoke('save_policy', { policy })
        showToast(formatMsg(t.value.policySaved, { name: policy.name }), 'success')
        await refresh(false, false)
      }
      catch (e) {
        errResult = String(e)
        showToast(errResult, 'error')
      }
    })
    return errResult
  }

  async function togglePolicy(policy: AutoForwardPolicy) {
    await savePolicy({ ...policy, enabled: !policy.enabled })
  }

  async function deletePolicy(id: string, cleanupRules: boolean) {
    await withBusy(`delPolicy:${id}`, async () => {
      try {
        await invoke('delete_policy', { id, cleanupRules })
        showToast(t.value.policyDeleted, 'success')
        await refresh(false, false)
      }
      catch (e) {
        showToast(String(e), 'error')
      }
    })
  }

  async function updateSettings(next: AppSettings) {
    await withBusy('updateSettings', async () => {
      try {
        await invoke('update_settings', { settings: next })
        await refresh(false, false)
      }
      catch (e) {
        showToast(String(e), 'error')
      }
    })
  }

  async function toggleAutoPaused() {
    await updateSettings({
      ...settings.value,
      auto_forward_paused: !settings.value.auto_forward_paused,
    })
  }

  async function toggleEmergencyStop() {
    await updateSettings({
      ...settings.value,
      emergency_stop: !settings.value.emergency_stop,
    })
  }

  async function cleanupIdleRules() {
    await withBusy('cleanupIdle', async () => {
      clog('Cleaning up non-running WSL forwarding rules…')
      try {
        const summary = await invoke<BatchSummary>('cleanup_idle_rules')
        if (summary.succeeded > 0)
          showToast(formatMsg(t.value.toastIdleCleaned, { n: summary.succeeded }), 'success')
        else
          showToast(t.value.noIdleRules, 'info')
        await refresh(false, false)
      }
      catch (e) {
        const msg = String(e)
        clog(`Idle rule cleanup failed: ${msg}`, 'error')
        showToast(msg, 'error')
      }
    })
  }

  function serviceUrl(svc: DiscoveredService): string | null {
    const port = svc.listen_port ?? svc.connect_port
    if (!port)
      return null
    if (svc.visibility === 'lan' && lanIps.value.length > 0)
      return `http://${lanIps.value[0]}:${port}`
    return `http://localhost:${port}`
  }

  async function openServiceUrl(svc: DiscoveredService) {
    const url = serviceUrl(svc)
    if (!url)
      return
    if (isTauriRuntime()) {
      try {
        await openUrl(url)
      }
      catch {
        window.open(url, '_blank')
      }
    }
    else {
      window.open(url, '_blank')
    }
  }

  async function showMainWindow() {
    if (isTauriRuntime())
      await invoke('show_main_window_cmd')
  }

  async function hidePopover() {
    if (isTauriRuntime())
      await invoke('hide_popover_cmd')
  }

  async function quitApp() {
    if (isTauriRuntime())
      await invoke('quit_app')
  }

  function inspectWindowsPort(port: number) {
    winPortsSearchQuery.value = String(port)
    winHighlightedExcludedPort.value = null
    activeNav.value = 'win_ports'
  }

  function inspectWindowsExcludedPort(port: number) {
    winPortsSearchQuery.value = ''
    winPortsShowExcluded.value = true
    winHighlightedExcludedPort.value = port
    activeNav.value = 'win_ports'
  }

  async function terminateWindowsProcess(pid: number, port: number, reclaim: boolean): Promise<boolean> {
    let ok = false
    await withBusy(`winKill:${pid}`, async () => {
      clog(`Terminating Windows PID ${pid} (port :${port}, reclaim=${reclaim})`)
      if (!isTauriRuntime()) {
        winPorts.value = winPorts.value.filter(p => p.pid !== pid)
        if (reclaim) {
          rules.value = rules.value.map(r =>
            r.avoided_from === port
              ? {
                  ...r,
                  listen_port: String(port),
                  avoided_from: null,
                  avoided_by_pid: null,
                  avoided_by_process: null,
                }
              : r,
          )
          services.value = services.value.map(s =>
            s.avoided_from === port
              ? {
                  ...s,
                  listen_port: port,
                  avoided_from: null,
                  avoided_by_pid: null,
                  avoided_by_process: null,
                }
              : s,
          )
        }
        showToast(
          formatMsg(reclaim ? t.value.toastPortReclaimed : t.value.toastProcessTerminated, { pid, port }),
          'success',
        )
        ok = true
        return
      }
      try {
        await invoke('terminate_windows_process', {
          pid,
          reclaimPort: reclaim ? port : null,
        })
        showToast(
          formatMsg(reclaim ? t.value.toastPortReclaimed : t.value.toastProcessTerminated, { pid, port }),
          'success',
        )
        await refresh(false, false)
        ok = true
      }
      catch (e) {
        const msg = String(e)
        clog(`Terminate Windows PID ${pid} failed: ${msg}`, 'error')
        showToast(`${t.value.winActionFailed}: ${msg}`, 'error')
      }
    })
    return ok
  }

  async function stopWindowsService(serviceName: string, port: number, reclaim: boolean): Promise<boolean> {
    let ok = false
    await withBusy(`winStopSvc:${serviceName}`, async () => {
      clog(`Stopping Windows service "${serviceName}" (port :${port}, reclaim=${reclaim})`)
      if (!isTauriRuntime()) {
        winPorts.value = winPorts.value.filter(p => !p.services.some(s => s.name === serviceName))
        if (reclaim) {
          rules.value = rules.value.map(r =>
            r.avoided_from === port
              ? {
                  ...r,
                  listen_port: String(port),
                  avoided_from: null,
                  avoided_by_pid: null,
                  avoided_by_process: null,
                }
              : r,
          )
          services.value = services.value.map(s =>
            s.avoided_from === port
              ? {
                  ...s,
                  listen_port: port,
                  avoided_from: null,
                  avoided_by_pid: null,
                  avoided_by_process: null,
                }
              : s,
          )
        }
        showToast(
          formatMsg(reclaim ? t.value.toastPortReclaimed : t.value.toastServiceStopped, { name: serviceName, port }),
          'success',
        )
        ok = true
        return
      }
      try {
        await invoke('stop_windows_service', {
          serviceName,
          reclaimPort: reclaim ? port : null,
        })
        showToast(
          formatMsg(reclaim ? t.value.toastPortReclaimed : t.value.toastServiceStopped, { name: serviceName, port }),
          'success',
        )
        await refresh(false, false)
        ok = true
      }
      catch (e) {
        const msg = String(e)
        clog(`Stop Windows service "${serviceName}" failed: ${msg}`, 'error')
        showToast(`${t.value.winActionFailed}: ${msg}`, 'error')
      }
    })
    return ok
  }

  async function restartAsAdmin() {
    await withBusy('restartAsAdmin', async () => {
      try {
        await invoke('restart_as_admin')
      }
      catch (e) {
        showToast(String(e), 'error')
      }
    })
  }

  async function init() {
    if (!initialized) {
      initialized = true
      if (isTauriRuntime()) {
        unlistenPortProxy = await listen('portproxy-changed', () => {
          refresh(false, true)
        })
        unlistenServices = await listen('services-updated', () => {
          refresh(false, false)
        })
        unlistenConfirmEmergency = await listen('confirm-emergency-stop', () => {
          emergencyConfirmOpen.value = true
        })
        await Promise.all([
          invoke<boolean>('is_admin')
            .then((v) => {
              adminStatus.value = v
            })
            .catch(() => {
              adminStatus.value = false
            }),
          refresh(false, false, true),
        ])
      }
      else if (isDemoMode()) {
        applySnapshot(createDemoSnapshot())
        adminStatus.value = true
        enabledCustomPanels.value = ['vite', 'docker']
        const demoTab = getDemoParam('tab')
        if (demoTab === 'rules' || demoTab === 'services' || demoTab === 'win_ports' || demoTab === 'policies' || demoTab === 'console' || demoTab === 'settings')
          activeNav.value = demoTab
        lastUpdated.value = '14:30:00'
      }
      else {
        lastUpdated.value = new Date().toLocaleTimeString()
      }
    }
    return () => {
      unlistenPortProxy?.()
      unlistenPortProxy = null
      unlistenServices?.()
      unlistenServices = null
      unlistenConfirmEmergency?.()
      unlistenConfirmEmergency = null
      initialized = false
    }
  }

  return {
    services,
    rules,
    policies,
    pinned,
    distros,
    dockerContainers,
    settings,
    watcherStatus,
    lanIps,
    excludedRanges,
    wslPorts,
    winPorts,
    dataErrors,
    debugLog,
    wslIp,
    adminStatus,
    lastUpdated,
    consoleLogs,
    activeNav,
    enabledCustomPanels,
    rulesSearchQuery,
    winPortsSearchQuery,
    winPortsShowExcluded,
    winHighlightedExcludedPort,
    emergencyConfirmOpen,
    outdatedRules,
    idleRules,
    forwardedConnectPorts,
    errorCount,
    winOtherPortsCount,
    winConflictPortsCount,
    isBusy,
    toggleCustomPanel,
    clog,
    clearLogs,
    detectIp,
    refresh,
    setServiceVisibility,
    setServicesVisibilityBatch,
    togglePinRule,
    togglePin,
    updatePinnedAlias,
    promoteAutoToManual,
    updateRule,
    updateServiceListenPort,
    previewBatchRules,
    addRulesBatch,
    deleteRule,
    deleteRules,
    toggleFirewall,
    toggleFirewallBatch,
    forwardPort,
    forwardAllPorts,
    syncRulesToWslIp,
    savePolicy,
    togglePolicy,
    deletePolicy,
    updateSettings,
    toggleAutoPaused,
    toggleEmergencyStop,
    cleanupIdleRules,
    serviceUrl,
    openServiceUrl,
    showMainWindow,
    hidePopover,
    quitApp,
    inspectWindowsPort,
    inspectWindowsExcludedPort,
    terminateWindowsProcess,
    stopWindowsService,
    restartAsAdmin,
    init,
  }
}
