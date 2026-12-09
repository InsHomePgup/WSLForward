<script setup lang="ts">
import type { WinOccupiedPort, WinPortOwnerKind } from '../types'
import { useClipboard } from '@vueuse/core'
import { computed, ref } from 'vue'
import { useForwardStore } from '../composables/useForwardStore'
import { formatMsg, useI18n } from '../i18n'

type WinFilter = 'default' | 'conflict' | 'windows_service' | 'process' | 'system' | 'forwarder'
type WinSort = 'conflict' | 'port_asc' | 'port_desc'

const { t } = useI18n()
const store = useForwardStore()
const { copy } = useClipboard()

const filterMode = ref<WinFilter>('default')
const sortMode = ref<WinSort>('conflict')
const copiedPathId = ref('')
const confirmState = ref<{ mode: 'service' | 'process', item: WinOccupiedPort } | null>(null)
const selectedServiceName = ref('')
const reclaimOnRelease = ref(true)

const excludedRangeImpacts = computed(() => {
  const blockedPorts = new Set<number>()
  for (const s of store.services.value) {
    if (s.avoided_from !== null && s.avoided_reason === 'excluded_range')
      blockedPorts.add(s.avoided_from)
    if (s.in_excluded_range && s.wsl_live)
      blockedPorts.add(s.listen_port ?? s.connect_port)
  }
  for (const r of store.rules.value) {
    if (r.avoided_from !== null && r.avoided_reason === 'excluded_range')
      blockedPorts.add(r.avoided_from)
  }
  const portList = Array.from(blockedPorts).sort((a, b) => a - b)
  return store.excludedRanges.value.map(([start, end]) => {
    const matched = portList.filter(p => p >= start && p <= end)
    const highlighted = store.winHighlightedExcludedPort.value !== null
      && store.winHighlightedExcludedPort.value >= start
      && store.winHighlightedExcludedPort.value <= end
    return {
      start,
      end,
      matched,
      highlighted,
    }
  })
})

const hasExcludedImpact = computed(() =>
  excludedRangeImpacts.value.some(r => r.matched.length > 0),
)

const otherOwnerPorts = computed(() =>
  store.winPorts.value.filter(p => p.owner_kind !== 'self_forwarder' && p.owner_kind !== 'wsl_relay'),
)
const conflictCount = computed(() =>
  store.winPorts.value.filter(p => p.conflicts_with_wsl || p.is_avoided_port).length,
)
const servicePortsCount = computed(() =>
  store.winPorts.value.filter(p => p.owner_kind === 'windows_service').length,
)
const processPortsCount = computed(() =>
  store.winPorts.value.filter(p => p.owner_kind === 'process').length,
)
const systemPortsCount = computed(() =>
  store.winPorts.value.filter(p => p.owner_kind === 'system').length,
)
const forwarderPortsCount = computed(() =>
  store.winPorts.value.filter(p => p.owner_kind === 'self_forwarder' || p.owner_kind === 'wsl_relay').length,
)

const filteredPorts = computed(() => {
  const q = store.winPortsSearchQuery.value.trim().toLowerCase()
  const list = store.winPorts.value.filter((item) => {
    if (!q) {
      if (filterMode.value === 'default' && (item.owner_kind === 'self_forwarder' || item.owner_kind === 'wsl_relay'))
        return false
      if (filterMode.value === 'conflict' && !item.conflicts_with_wsl && !item.is_avoided_port)
        return false
      if (filterMode.value === 'windows_service' && item.owner_kind !== 'windows_service')
        return false
      if (filterMode.value === 'process' && item.owner_kind !== 'process')
        return false
      if (filterMode.value === 'system' && item.owner_kind !== 'system')
        return false
      if (filterMode.value === 'forwarder' && item.owner_kind !== 'self_forwarder' && item.owner_kind !== 'wsl_relay')
        return false
      return true
    }

    if (filterMode.value === 'conflict' && !item.conflicts_with_wsl && !item.is_avoided_port)
      return false
    if (filterMode.value === 'windows_service' && item.owner_kind !== 'windows_service')
      return false
    if (filterMode.value === 'process' && item.owner_kind !== 'process')
      return false
    if (filterMode.value === 'system' && item.owner_kind !== 'system')
      return false
    if (filterMode.value === 'forwarder' && item.owner_kind !== 'self_forwarder' && item.owner_kind !== 'wsl_relay')
      return false

    const svcHay = item.services.map(s => `${s.name} ${s.display_name}`.toLowerCase()).join(' ')
    const wslHay = item.conflict_wsl_services.join(' ').toLowerCase()
    const addrHay = item.listen_addrs.join(' ').toLowerCase()
    return (
      String(item.port).includes(q)
      || String(item.pid).includes(q)
      || item.process_name.toLowerCase().includes(q)
      || (item.exe_path ?? '').toLowerCase().includes(q)
      || svcHay.includes(q)
      || wslHay.includes(q)
      || addrHay.includes(q)
    )
  })

  return [...list].sort((a, b) => {
    if (sortMode.value === 'conflict') {
      const ca = a.conflicts_with_wsl
        ? 0
        : a.is_avoided_port ? 1 : 2
      const cb = b.conflicts_with_wsl
        ? 0
        : b.is_avoided_port ? 1 : 2
      if (ca !== cb)
        return ca - cb
      return a.port - b.port || a.pid - b.pid
    }
    if (sortMode.value === 'port_desc')
      return b.port - a.port || b.pid - a.pid
    return a.port - b.port || a.pid - b.pid
  })
})

const sortLabel = computed(() => {
  if (sortMode.value === 'conflict')
    return t.value.sortWinConflictFirst
  if (sortMode.value === 'port_desc')
    return t.value.sortPortDesc
  return t.value.sortPortAsc
})

function cycleSort() {
  if (sortMode.value === 'conflict')
    sortMode.value = 'port_asc'
  else if (sortMode.value === 'port_asc')
    sortMode.value = 'port_desc'
  else
    sortMode.value = 'conflict'
}

function ownerLabel(kind: WinPortOwnerKind): string {
  switch (kind) {
    case 'windows_service':
      return t.value.ownerWindowsService
    case 'process':
      return t.value.ownerProcess
    case 'system':
      return t.value.ownerSystem
    case 'wsl_relay':
      return t.value.ownerWslRelay
    case 'self_forwarder':
      return t.value.ownerSelfForwarder
  }
}

function ownerBadgeClass(kind: WinPortOwnerKind): string {
  switch (kind) {
    case 'windows_service':
      return 'bg-md-secondary-container text-md-on-secondary-container'
    case 'process':
      return 'bg-md-primary-container/75 text-md-on-primary-container'
    case 'system':
      return 'bg-md-surface-container text-md-on-surface-variant'
    case 'wsl_relay':
      return 'bg-md-tertiary-container/70 text-md-on-tertiary-container'
    case 'self_forwarder':
      return 'bg-md-success-container/70 text-md-on-success-container'
  }
}

function copyExePath(item: WinOccupiedPort) {
  if (!item.exe_path)
    return
  copy(item.exe_path)
  copiedPathId.value = item.id
  window.setTimeout(() => {
    if (copiedPathId.value === item.id)
      copiedPathId.value = ''
  }, 1500)
}

function isActionBusy(item: WinOccupiedPort): boolean {
  if (store.isBusy(`winKill:${item.pid}`))
    return true
  return item.services.some(s => store.isBusy(`winStopSvc:${s.name}`))
}

function openConfirm(mode: 'service' | 'process', item: WinOccupiedPort) {
  confirmState.value = { mode, item }
  reclaimOnRelease.value = item.conflicts_with_wsl || item.is_avoided_port
  if (mode === 'service') {
    const firstStoppable = item.services.find(s => s.can_stop) ?? item.services[0]
    selectedServiceName.value = firstStoppable?.name ?? ''
  }
  else {
    selectedServiceName.value = ''
  }
}

const confirmBusy = computed(() => {
  const cur = confirmState.value
  if (!cur)
    return false
  return cur.mode === 'service'
    ? store.isBusy(`winStopSvc:${selectedServiceName.value}`)
    : store.isBusy(`winKill:${cur.item.pid}`)
})

async function executeConfirm() {
  const cur = confirmState.value
  if (!cur)
    return
  const ok = cur.mode === 'service'
    ? await store.stopWindowsService(selectedServiceName.value, cur.item.port, reclaimOnRelease.value)
    : await store.terminateWindowsProcess(cur.item.pid, cur.item.port, reclaimOnRelease.value)
  if (ok)
    confirmState.value = null
}

function resetFilters() {
  store.winPortsSearchQuery.value = ''
  filterMode.value = 'default'
}
</script>

<template>
  <section class="p-5 flex flex-col gap-3.5 h-full overflow-hidden">
    <div class="flex shrink-0 flex-wrap gap-3 items-start justify-between">
      <div>
        <h1 class="text-[20px] text-md-on-surface tracking-tight font-semibold m-0">
          {{ t.winPortsTitle }}
        </h1>
        <p class="text-[12px] text-md-on-surface-variant m-0 mt-0.5">
          {{ t.winPortsSubtitle }}
        </p>
      </div>

      <div class="flex flex-wrap gap-2.5 items-center">
        <div class="px-2.5 py-1 border border-md-outline-variant/40 rounded-xl bg-md-surface-low/80 flex gap-3 cursor-default select-none items-center">
          <div class="flex gap-1.5 items-center">
            <span class="text-[11px] text-md-on-surface-variant">{{ t.kpiWinOccupied }}</span>
            <span class="text-[12px] text-md-on-surface font-semibold tabular-nums">{{ otherOwnerPorts.length }}</span>
          </div>
          <template v-if="conflictCount > 0">
            <span class="bg-md-outline-variant/50 h-3.5 w-px" />
            <div class="flex gap-1.5 items-center">
              <span class="text-[11px] text-md-warning">{{ t.kpiWinConflicts }}</span>
              <span class="text-[12px] text-md-warning font-semibold tabular-nums">{{ conflictCount }}</span>
            </div>
          </template>
          <span class="bg-md-outline-variant/50 h-3.5 w-px" />
          <div class="flex gap-1.5 items-center">
            <span class="text-[11px] text-md-on-surface-variant">{{ t.kpiWinServices }}</span>
            <span class="text-[12px] text-md-primary font-semibold tabular-nums">{{ servicePortsCount }}</span>
          </div>
          <span class="bg-md-outline-variant/50 h-3.5 w-px" />
          <button
            type="button"
            class="flex gap-1.5 cursor-pointer items-center hover:text-md-primary"
            @click="store.winPortsShowExcluded.value = !store.winPortsShowExcluded.value"
          >
            <span class="text-[11px]" :class="hasExcludedImpact ? 'text-md-warning font-semibold' : 'text-md-on-surface-variant'">{{ t.kpiExcludedRanges }}</span>
            <span class="text-[12px] font-semibold tabular-nums" :class="hasExcludedImpact ? 'text-md-warning' : 'text-md-on-surface'">{{ store.excludedRanges.value.length }}</span>
            <span
              class="text-[14px] text-md-on-surface-variant"
              :class="store.winPortsShowExcluded.value ? 'i-material-symbols-expand-less-rounded' : 'i-material-symbols-expand-more-rounded'"
            />
          </button>
        </div>

        <button
          type="button"
          class="m3-btn-tonal h-8"
          :disabled="store.isBusy('refresh')"
          @click="store.refresh(true)"
        >
          <span
            class="i-material-symbols-refresh-rounded text-[16px]"
            :class="store.isBusy('refresh') ? 'animate-spin' : ''"
          />
          <span>{{ t.refresh }}</span>
        </button>
      </div>
    </div>

    <div
      v-if="store.winPortsShowExcluded.value || hasExcludedImpact"
      class="p-3.5 border border-md-outline-variant/50 rounded-2xl bg-md-surface-low flex shrink-0 flex-col gap-2"
    >
      <div class="flex gap-2 items-center justify-between">
        <div class="flex gap-2 items-center">
          <span class="i-material-symbols-block-rounded text-[16px] text-md-warning" />
          <span class="text-[12px] text-md-on-surface font-semibold">{{ t.excludedRangesPanelTitle }}</span>
        </div>
        <button
          v-if="store.winPortsShowExcluded.value"
          type="button"
          class="m3-icon-btn h-6 w-6"
          @click="store.winPortsShowExcluded.value = false; store.winHighlightedExcludedPort.value = null"
        >
          <span class="i-material-symbols-close-rounded text-[15px]" />
        </button>
      </div>
      <p class="text-[11px] text-md-on-surface-variant m-0">
        {{ t.excludedRangesPanelHint }}
      </p>
      <div class="flex flex-wrap gap-1.5">
        <span
          v-for="(rng, idx) in excludedRangeImpacts"
          :key="idx"
          class="text-[11px] font-mono font-semibold px-2 py-0.5 rounded-md inline-flex gap-1.5 items-center"
          :class="rng.highlighted
            ? 'bg-md-error-container text-md-on-error-container ring-2 ring-md-error/60'
            : rng.matched.length > 0
              ? 'bg-md-warning-container text-md-on-warning-container ring-1 ring-md-warning/50'
              : 'bg-md-warning-container/60 text-md-on-warning-container'"
        >
          <span>{{ rng.start === rng.end ? rng.start : `${rng.start}–${rng.end}` }}</span>
          <span v-if="rng.matched.length > 0" class="text-[10px] font-sans">
            ({{ rng.matched.map(p => formatMsg(t.excludedRangeBlocksWsl, { port: p })).join(', ') }})
          </span>
        </span>
      </div>
    </div>

    <div class="flex shrink-0 flex-wrap gap-2 items-center justify-between">
      <div class="flex flex-wrap gap-2 items-center">
        <div class="relative">
          <span class="i-material-symbols-search-rounded text-[17px] text-md-on-surface-variant pointer-events-none left-3 top-1/2 absolute -translate-y-1/2" />
          <input
            v-model="store.winPortsSearchQuery.value"
            :placeholder="t.searchWinPortsPlaceholder"
            class="text-[12px] text-md-on-surface pl-9 pr-8 outline-none border border-transparent rounded-full bg-md-surface-low h-8 w-68 transition-all placeholder:text-md-on-surface-variant/70 focus:border-md-primary focus:bg-md-surface-lowest"
          >
          <button
            v-if="store.winPortsSearchQuery.value"
            type="button"
            class="text-md-on-surface-variant cursor-pointer right-2 top-1/2 absolute hover:text-md-on-surface -translate-y-1/2"
            @click="store.winPortsSearchQuery.value = ''"
          >
            <span class="i-material-symbols-close-rounded text-[15px]" />
          </button>
        </div>

        <div class="flex flex-wrap gap-1.5 items-center">
          <button
            v-for="tab in ([
              ['default', t.filterWinDefault, otherOwnerPorts.length],
              ['conflict', t.filterWinConflicts, conflictCount],
              ['windows_service', t.filterWinServices, servicePortsCount],
              ['process', t.filterWinProcesses, processPortsCount],
              ['system', t.filterWinSystem, systemPortsCount],
              ['forwarder', t.filterWinForwarder, forwarderPortsCount],
            ] as [WinFilter, string, number][])"
            :key="tab[0]"
            type="button"
            class="text-[11px] font-medium px-2.5 rounded-full inline-flex gap-1 h-7 cursor-pointer transition-colors items-center"
            :class="filterMode === tab[0]
              ? tab[0] === 'conflict'
                ? 'bg-md-warning-container text-md-on-warning-container font-semibold'
                : 'bg-md-secondary-container text-md-on-secondary-container font-semibold'
              : 'border border-md-outline-variant/70 text-md-on-surface-variant hover:bg-md-on-surface/5'"
            @click="filterMode = tab[0]"
          >
            <span>{{ tab[1] }}</span>
            <span v-if="tab[2] > 0" class="text-[10px] opacity-80 tabular-nums">({{ tab[2] }})</span>
          </button>
        </div>
      </div>

      <button
        type="button"
        class="text-[12px] text-md-on-surface-variant font-medium px-3 border border-md-outline-variant rounded-full inline-flex gap-1.5 h-8 cursor-pointer transition-colors items-center hover:text-md-on-surface hover:bg-md-on-surface/5"
        @click="cycleSort"
      >
        <span class="i-material-symbols-swap-vert-rounded text-[15px]" />
        <span>{{ sortLabel }}</span>
      </button>
    </div>

    <div
      v-if="filteredPorts.length === 0"
      class="p-8 text-center m3-card flex flex-1 flex-col items-center justify-center"
    >
      <span class="i-material-symbols-desktop-windows-rounded text-3xl text-md-on-surface-variant/60 mb-2" />
      <h2 class="text-[15px] text-md-on-surface font-semibold m-0">
        {{ t.noWinPortsTitle }}
      </h2>
      <p class="text-[12px] text-md-on-surface-variant m-0 mt-1 max-w-sm">
        {{ t.noWinPortsDesc }}
      </p>
      <button
        v-if="store.winPortsSearchQuery.value || filterMode !== 'default'"
        type="button"
        class="m3-btn-text text-md-primary mt-2"
        @click="resetFilters"
      >
        {{ t.clearFilters }}
      </button>
    </div>

    <div v-else class="m3-card flex flex-1 flex-col min-h-0 overflow-hidden">
      <div class="flex-1 overflow-y-auto">
        <table class="text-[12px] text-left w-full border-collapse">
          <thead class="bg-md-surface-low/95 top-0 sticky z-10 backdrop-blur-sm">
            <tr class="text-[11px] text-md-on-surface-variant tracking-wide font-semibold border-b border-md-outline-variant/60 uppercase">
              <th class="px-4 py-2.5 whitespace-nowrap">
                {{ t.colWinPort }}
              </th>
              <th class="px-3 py-2.5 whitespace-nowrap">
                {{ t.colWinProcess }}
              </th>
              <th class="px-3 py-2.5 whitespace-nowrap">
                {{ t.colWinCategory }}
              </th>
              <th class="px-4 py-2.5 text-right whitespace-nowrap">
                {{ t.colWinActions }}
              </th>
            </tr>
          </thead>

          <tbody>
            <tr
              v-for="item in filteredPorts"
              :key="item.id"
              class="border-b border-md-outline-variant/35 transition-colors"
              :class="item.conflicts_with_wsl ? 'bg-md-warning-container/20 hover:bg-md-warning-container/30' : 'hover:bg-md-surface-low/60'"
            >
              <td class="px-4 py-2.5 align-top">
                <div class="flex flex-col gap-1">
                  <div class="flex flex-wrap gap-1.5 items-center">
                    <span
                      class="text-[12px] font-mono font-semibold px-2 py-0.5 rounded-md tabular-nums"
                      :class="item.conflicts_with_wsl || item.is_avoided_port
                        ? 'bg-md-warning-container text-md-on-warning-container'
                        : 'bg-md-surface-low text-md-on-surface border border-md-outline-variant/50'"
                    >
                      :{{ item.port }}
                    </span>
                    <span
                      v-if="item.has_ipv4"
                      class="text-[10px] text-md-on-surface-variant font-mono px-1.5 py-0.2 rounded bg-md-surface-container"
                    >
                      IPv4
                    </span>
                    <span
                      v-if="item.has_ipv6"
                      class="text-[10px] text-md-on-surface-variant font-mono px-1.5 py-0.2 rounded bg-md-surface-container"
                    >
                      IPv6
                    </span>
                    <span
                      v-if="item.conflicts_with_wsl"
                      class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container inline-flex gap-1 items-center"
                    >
                      <span class="i-material-symbols-warning-rounded text-[12px]" />
                      {{ t.blocksWslPort }}
                    </span>
                    <span
                      v-if="item.is_avoided_port"
                      class="text-[10px] text-md-on-warning-container font-medium px-2 py-0.5 rounded-full bg-md-warning-container/80"
                    >
                      {{ t.avoidedWslPort }}
                    </span>
                  </div>

                  <div class="text-[10px] text-md-on-surface-variant font-mono flex flex-wrap gap-1">
                    <span v-for="addr in item.listen_addrs" :key="addr">
                      {{ addr }}:{{ item.port }}
                    </span>
                  </div>

                  <div v-if="item.conflict_wsl_services.length > 0" class="flex flex-wrap gap-1">
                    <span
                      v-for="wslSvc in item.conflict_wsl_services"
                      :key="wslSvc"
                      class="text-[10px] text-md-on-warning-container font-medium px-1.5 py-0.2 rounded bg-md-warning-container/60"
                    >
                      WSL: {{ wslSvc }}
                    </span>
                  </div>
                </div>
              </td>

              <td class="px-3 py-2.5 align-top">
                <div class="flex flex-col gap-1 min-w-0">
                  <div v-if="item.services.length > 0" class="flex flex-wrap gap-1.5 items-center">
                    <span class="text-[13px] text-md-on-surface font-semibold">
                      {{ item.services[0].display_name || item.services[0].name }}
                    </span>
                    <span class="text-[10px] text-md-on-secondary-container font-mono px-1.5 py-0.2 rounded bg-md-secondary-container/70">
                      {{ item.services[0].name }}
                    </span>
                    <span
                      v-if="item.services.length > 1"
                      class="text-[10px] text-md-on-surface-variant px-1.5 py-0.2 rounded bg-md-surface-container"
                    >
                      +{{ item.services.length - 1 }}
                    </span>
                  </div>

                  <div class="flex flex-wrap gap-1.5 items-center">
                    <span
                      :class="item.services.length === 0 ? 'text-[13px] font-semibold text-md-on-surface' : 'text-[11px] text-md-on-surface-variant'"
                    >
                      {{ item.process_name }}
                    </span>
                    <span class="text-[10px] text-md-on-surface-variant font-mono px-1.5 py-0.2 rounded bg-md-surface-container tabular-nums">
                      PID {{ item.pid }}
                    </span>
                  </div>

                  <div v-if="item.exe_path" class="flex gap-1 max-w-md min-w-0 items-center">
                    <span
                      class="text-[10px] text-md-on-surface-variant/85 font-mono truncate"
                      :title="item.exe_path"
                    >
                      {{ item.exe_path }}
                    </span>
                    <button
                      type="button"
                      class="m3-icon-btn shrink-0 h-5 w-5"
                      :title="copiedPathId === item.id ? t.pathCopied : t.copyPath"
                      @click="copyExePath(item)"
                    >
                      <span
                        class="text-[12px]"
                        :class="copiedPathId === item.id ? 'i-material-symbols-check-rounded text-md-success' : 'i-material-symbols-content-copy-rounded'"
                      />
                    </button>
                  </div>
                </div>
              </td>

              <td class="px-3 py-2.5 align-top whitespace-nowrap">
                <span
                  class="text-[10px] font-semibold px-2 py-0.5 rounded-full inline-flex items-center"
                  :class="ownerBadgeClass(item.owner_kind)"
                >
                  {{ ownerLabel(item.owner_kind) }}
                </span>
              </td>

              <td class="px-4 py-2.5 text-right align-top whitespace-nowrap">
                <div class="inline-flex gap-1.5 items-center justify-end">
                  <button
                    v-if="item.can_stop_service"
                    type="button"
                    class="text-[11px] px-2.5 h-7"
                    :class="item.conflicts_with_wsl || item.is_avoided_port ? 'm3-btn-filled' : 'm3-btn-tonal'"
                    :disabled="!store.adminStatus.value || isActionBusy(item)"
                    @click="openConfirm('service', item)"
                  >
                    <span
                      class="text-[14px]"
                      :class="isActionBusy(item) ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-stop-circle-rounded'"
                    />
                    <span>{{ item.conflicts_with_wsl || item.is_avoided_port ? t.stopAndReclaim : t.stopService }}</span>
                  </button>

                  <button
                    v-else-if="item.can_terminate"
                    type="button"
                    class="text-[11px] px-2.5 h-7"
                    :class="item.conflicts_with_wsl || item.is_avoided_port ? 'm3-btn-danger' : 'm3-btn-outlined'"
                    :disabled="!store.adminStatus.value || isActionBusy(item)"
                    @click="openConfirm('process', item)"
                  >
                    <span
                      class="text-[14px]"
                      :class="isActionBusy(item) ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-close-rounded'"
                    />
                    <span>{{ item.conflicts_with_wsl || item.is_avoided_port ? t.killAndReclaim : t.killProcess }}</span>
                  </button>

                  <span
                    v-else
                    class="text-[10px] text-md-on-surface-variant px-2 py-1 rounded-full bg-md-surface-container inline-flex gap-1 cursor-help items-center"
                    :title="t.protectedReasonHint"
                  >
                    <span class="i-material-symbols-shield-lock-rounded text-[13px]" />
                    <span>{{ t.protectedLabel }}</span>
                  </span>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>

    <Teleport to="body">
      <div
        v-if="confirmState"
        class="p-4 bg-black/45 flex items-center inset-0 justify-center fixed z-50 backdrop-blur-[2px]"
        @click.self="!confirmBusy && (confirmState = null)"
      >
        <div class="p-5 border border-md-outline-variant/60 rounded-3xl bg-md-surface-lowest flex flex-col gap-4 max-w-md w-full shadow-2xl">
          <div class="flex gap-2.5 items-center">
            <div class="text-md-on-error-container rounded-2xl bg-md-error-container flex shrink-0 h-10 w-10 items-center justify-center">
              <span
                class="text-[20px]"
                :class="confirmState.mode === 'service' ? 'i-material-symbols-stop-circle-rounded' : 'i-material-symbols-warning-rounded'"
              />
            </div>
            <div>
              <h3 class="text-[16px] text-md-on-surface font-semibold m-0">
                {{ confirmState.mode === 'service' ? t.confirmStopServiceTitle : t.confirmKillProcessTitle }}
              </h3>
              <p class="text-[11px] text-md-on-surface-variant font-mono m-0 mt-0.5">
                :{{ confirmState.item.port }} · {{ confirmState.item.process_name }} (PID {{ confirmState.item.pid }})
              </p>
            </div>
          </div>

          <p class="text-[12px] text-md-on-surface-variant leading-relaxed m-0">
            {{
              formatMsg(t.confirmReleaseDesc, {
                port: confirmState.item.port,
                target: confirmState.mode === 'service' ? t.confirmTargetService : t.confirmTargetProcess,
              })
            }}
          </p>

          <div
            v-if="confirmState.mode === 'service' && confirmState.item.services.filter(s => s.can_stop).length > 1"
            class="flex flex-col gap-1.5"
          >
            <label class="text-[11px] text-md-on-surface-variant font-semibold">{{ t.selectServiceToStop }}</label>
            <select v-model="selectedServiceName" class="m3-input w-full">
              <option
                v-for="svc in confirmState.item.services.filter(s => s.can_stop)"
                :key="svc.name"
                :value="svc.name"
              >
                {{ svc.display_name }} ({{ svc.name }})
              </option>
            </select>
          </div>

          <div
            v-if="confirmState.item.conflict_wsl_services.length > 0"
            class="text-[11px] text-md-on-warning-container p-2.5 rounded-xl bg-md-warning-container/60 flex flex-col gap-1"
          >
            <span v-for="wslSvc in confirmState.item.conflict_wsl_services" :key="wslSvc">
              WSL: {{ wslSvc }}
            </span>
          </div>

          <label class="text-[12px] text-md-on-surface px-3 py-2 border border-md-outline-variant/60 rounded-2xl flex gap-2.5 cursor-pointer items-center">
            <input v-model="reclaimOnRelease" type="checkbox" class="accent-md-primary rounded h-4 w-4">
            <span>{{ formatMsg(t.reclaimPortCheckbox, { port: confirmState.item.port }) }}</span>
          </label>

          <div class="flex gap-2 justify-end">
            <button
              type="button"
              class="m3-btn-text"
              :disabled="confirmBusy"
              @click="confirmState = null"
            >
              {{ t.cancel }}
            </button>
            <button
              type="button"
              class="m3-btn-danger"
              :disabled="confirmBusy || (confirmState.mode === 'service' && !selectedServiceName)"
              @click="executeConfirm"
            >
              <span
                v-if="confirmBusy"
                class="i-material-symbols-progress-activity text-[15px] animate-spin"
              />
              <span>{{ confirmState.mode === 'service' ? t.confirmStopServiceBtn : t.confirmKillProcessBtn }}</span>
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </section>
</template>
