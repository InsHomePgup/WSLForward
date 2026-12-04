import type {
  AllData,
  ConsoleEntry,
  DockerContainer,
  NavTab,
  PortProxyRule,
  SyncRuleTarget,
  SyncSummary,
} from '../types'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { computed, ref } from 'vue'
import { formatMsg, useI18n } from '../i18n'
import { useToast } from './useToast'

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

const rules = ref<PortProxyRule[]>([])
const wslPorts = ref<number[]>([])
const dockerContainers = ref<DockerContainer[]>([])
const dataErrors = ref<string[]>([])
const debugLog = ref<string[]>([])

const wslIp = ref('')
const adminStatus = ref(false)
const lastUpdated = ref('')
const consoleLogs = ref<ConsoleEntry[]>([])
const busyKeys = ref<Set<string>>(new Set())

const activeNav = ref<NavTab>('rules')
const rulesSearchQuery = ref('')

let unlistenPortProxy: (() => void) | null = null
let initialized = false

export function useForwardStore() {
  const { t } = useI18n()
  const { showToast } = useToast()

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
    return rules.value.filter(r => r.connect_addr !== ip)
  })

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

  async function refresh(notify = false) {
    await withBusy('refresh', async () => {
      if (!isTauriRuntime()) {
        lastUpdated.value = new Date().toLocaleTimeString()
        return
      }
      try {
        const data = await invoke<AllData>('get_all_data')
        rules.value = data.rules
        wslPorts.value = data.wsl_ports
        dockerContainers.value = data.docker_containers
        dataErrors.value = data.errors
        debugLog.value = data.debug_log
        for (const err of data.errors)
          clog(err, 'error')
        for (const line of data.debug_log)
          clog(line)
        clog(`Refresh OK — ${data.rules.length} rules, ${data.wsl_ports.length} WSL ports, ${data.docker_containers.length} containers`)
        lastUpdated.value = new Date().toLocaleTimeString()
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

  async function addRule(payload: {
    listenAddr: string
    listenPort: string
    connectAddr: string
    connectPort: string
    allowLan?: boolean
  }): Promise<string | null> {
    const la = payload.listenAddr.trim()
    const lp = payload.listenPort.trim()
    const ca = payload.connectAddr.trim()
    const cp = payload.connectPort.trim()

    const missing: string[] = []
    if (!la)
      missing.push(t.value.fieldListenAddr)
    if (!lp)
      missing.push(t.value.fieldListenPort)
    if (!ca)
      missing.push(t.value.fieldConnectAddr)
    if (!cp)
      missing.push(t.value.fieldConnectPort)

    if (missing.length > 0) {
      const msg = `${t.value.missing}: ${missing.join(', ')}`
      clog(`Add rule validation failed: ${msg}`, 'warn')
      return msg
    }

    const lpNum = Number(lp)
    const cpNum = Number(cp)
    if (!Number.isInteger(lpNum) || !Number.isInteger(cpNum) || lpNum < 1 || lpNum > 65535 || cpNum < 1 || cpNum > 65535) {
      clog(`Add rule validation failed: ${t.value.portRangeError}`, 'warn')
      return t.value.portRangeError
    }

    let errResult: string | null = null
    await withBusy('addRule', async () => {
      clog(`Adding rule: ${la}:${lp} → ${ca}:${cp}`)
      try {
        await invoke('add_rule', { la, lp, ca, cp })
        clog('Rule added successfully')
        if (payload.allowLan) {
          clog(`Opening LAN access for port ${lp}`)
          try {
            await invoke('add_firewall_rule', { port: lp })
            clog(`LAN access opened for port ${lp}`)
          }
          catch (fwErr) {
            const fwMsg = String(fwErr)
            clog(`Firewall rule failed: ${fwMsg}`, 'warn')
            showToast(`${t.value.firewallFailed}: ${fwMsg}`, 'warning')
          }
        }
        showToast(formatMsg(t.value.toastRuleAdded, { la, lp, ca, cp }), 'success')
        await refresh()
      }
      catch (e) {
        errResult = String(e)
        clog(`Add rule failed: ${errResult}`, 'error')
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
        clog(`Deleted: ${rule.listen_addr}:${rule.listen_port}`)
        showToast(formatMsg(t.value.toastRuleDeleted, { la: rule.listen_addr, lp: rule.listen_port }), 'success')
        await refresh()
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
      let okCount = 0
      for (const rule of targetRules) {
        clog(`Deleting rule: ${rule.listen_addr}:${rule.listen_port}`)
        try {
          await invoke('delete_rule', { la: rule.listen_addr, lp: rule.listen_port })
          clog(`Deleted: ${rule.listen_addr}:${rule.listen_port}`)
          okCount++
        }
        catch (e) {
          const msg = String(e)
          clog(`Delete failed: ${msg}`, 'error')
          showToast(`${t.value.deleteFailed}: ${msg}`, 'error')
        }
      }
      if (okCount > 0)
        showToast(formatMsg(t.value.toastRulesDeleted, { n: okCount }), 'success')
      await refresh()
    })
  }

  async function forwardPort(port: number) {
    const ip = wslIp.value.trim()
    if (!ip) {
      clog('Forward failed: WSL IP not set', 'warn')
      showToast(t.value.wslIpNotSet, 'warning')
      return
    }
    await withBusy(`forward:${port}`, async () => {
      clog(`Forwarding port ${port} → ${ip}:${port}`)
      try {
        await invoke('forward_port', { hostPort: port, wslIp: ip })
        clog(`Port ${port} forwarded`)
        showToast(formatMsg(t.value.toastPortForwarded, { port, ip }), 'success')
        await refresh()
      }
      catch (e) {
        const msg = String(e)
        clog(`Forward port ${port} failed: ${msg}`, 'error')
        showToast(`${t.value.forwardFailed}: ${msg}`, 'error')
      }
    })
  }

  async function forwardAllPorts(container: DockerContainer) {
    const ip = wslIp.value.trim()
    if (!ip) {
      clog('Forward all failed: WSL IP not set', 'warn')
      showToast(t.value.wslIpNotSet, 'warning')
      return
    }
    await withBusy(`forwardAll:${container.id}`, async () => {
      let count = 0
      for (const p of container.ports) {
        if (forwardedConnectPorts.value.has(p.host_port))
          continue
        clog(`Forwarding port ${p.host_port} → ${ip}:${p.host_port}`)
        try {
          await invoke('forward_port', { hostPort: p.host_port, wslIp: ip })
          count++
        }
        catch (e) {
          const msg = String(e)
          clog(`Forward port ${p.host_port} failed: ${msg}`, 'error')
          showToast(`${t.value.forwardFailed}: ${msg}`, 'error')
        }
      }
      if (count > 0)
        showToast(formatMsg(t.value.toastPortForwarded, { port: `${count}×`, ip }), 'success')
      await refresh()
    })
  }

  async function toggleFirewall(rule: PortProxyRule) {
    const opening = !rule.firewall_open
    await withBusy(`firewall:${rule.listen_port}`, async () => {
      clog(`${opening ? 'Opening' : 'Closing'} LAN access for port ${rule.listen_port}`)
      try {
        await invoke(opening ? 'add_firewall_rule' : 'remove_firewall_rule', { port: rule.listen_port })
        clog(`LAN access ${opening ? 'opened' : 'closed'} for port ${rule.listen_port}`)
        showToast(
          formatMsg(opening ? t.value.toastLanOpened : t.value.toastLanClosed, { port: rule.listen_port }),
          'success',
        )
        await refresh()
      }
      catch (e) {
        const msg = String(e)
        clog(`Firewall toggle failed: ${msg}`, 'error')
        showToast(`${t.value.firewallFailed}: ${msg}`, 'error')
      }
    })
  }

  async function syncRulesToWslIp(targetRules?: PortProxyRule[]) {
    const ip = wslIp.value.trim()
    if (!ip) {
      showToast(t.value.wslIpNotSet, 'warning')
      return
    }
    const list = targetRules ?? outdatedRules.value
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
          for (const err of summary.failed)
            clog(`Sync failed: ${err}`, 'error')
          showToast(
            formatMsg(t.value.toastSyncPartial, { ok: summary.updated, fail: summary.failed.length }),
            'warning',
          )
        }
        else {
          clog(`Synced ${summary.updated} rule(s) to ${ip}`)
          showToast(formatMsg(t.value.toastSynced, { n: summary.updated, ip }), 'success')
        }
        await refresh()
      }
      catch (e) {
        const msg = String(e)
        clog(`Sync failed: ${msg}`, 'error')
        showToast(msg, 'error')
      }
    })
  }

  async function restartAsAdmin() {
    await withBusy('restartAsAdmin', async () => {
      clog('Requesting elevation…')
      try {
        await invoke('restart_as_admin')
      }
      catch (e) {
        const msg = String(e)
        clog(`Elevation failed: ${msg}`, 'error')
        showToast(msg, 'error')
      }
    })
  }

  async function init() {
    if (!initialized) {
      initialized = true
      if (isTauriRuntime()) {
        try {
          adminStatus.value = await invoke<boolean>('is_admin')
        }
        catch {
          adminStatus.value = false
        }
        await detectIp()
        await refresh()
        unlistenPortProxy = await listen('portproxy-changed', () => {
          refresh()
        })
      }
      else {
        lastUpdated.value = new Date().toLocaleTimeString()
      }
    }
    return () => {
      unlistenPortProxy?.()
      unlistenPortProxy = null
      initialized = false
    }
  }

  return {
    rules,
    wslPorts,
    dockerContainers,
    dataErrors,
    debugLog,
    wslIp,
    adminStatus,
    lastUpdated,
    consoleLogs,
    activeNav,
    rulesSearchQuery,
    outdatedRules,
    forwardedConnectPorts,
    errorCount,
    isBusy,
    clog,
    clearLogs,
    detectIp,
    refresh,
    addRule,
    deleteRule,
    deleteRules,
    forwardPort,
    forwardAllPorts,
    toggleFirewall,
    syncRulesToWslIp,
    restartAsAdmin,
    init,
  }
}
