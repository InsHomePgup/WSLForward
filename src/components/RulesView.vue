<script setup lang="ts">
import type { PortProxyRule } from '../types'
import { useClipboard } from '@vueuse/core'
import { computed, ref, watch } from 'vue'
import { useForwardStore } from '../composables/useForwardStore'
import { getDemoParam, isDemoMode } from '../demo/mockSnapshot'
import { formatMsg, useI18n } from '../i18n'
import M3Switch from './M3Switch.vue'

const emit = defineEmits<{
  (e: 'openAddRule'): void
  (e: 'openEditRule', rule: PortProxyRule): void
}>()

type FilterMode = 'all' | 'pinned' | 'active' | 'lan' | 'outdated' | 'auto' | 'manual' | 'conflict'
type RuleSortBy = 'listen_port' | 'status'
type SortDir = 'asc' | 'desc'
type ViewMode = 'card' | 'list'

interface RuleGroupRow {
  kind: 'group'
  id: string
  listen_addr: string
  connect_addr: string
  start_listen_port: number
  end_listen_port: number
  start_connect_port: number
  end_connect_port: number
  source: PortProxyRule['source']
  items: PortProxyRule[]
}

interface RuleSingleRow {
  kind: 'single'
  id: string
  rule: PortProxyRule
}

type DisplayRow = RuleGroupRow | RuleSingleRow

const { t } = useI18n()
const store = useForwardStore()
const { copy } = useClipboard()

const filterMode = ref<FilterMode>('all')
const sortBy = ref<RuleSortBy>('listen_port')
const sortDir = ref<SortDir>('asc')
const foldConsecutive = ref(true)
const expandedGroups = ref<Set<string>>(new Set())
const selectedKeys = ref<Set<string>>(new Set())
const copiedRuleKey = ref('')
const storedRulesView = isDemoMode() && getDemoParam('view')
  ? getDemoParam('view')
  : localStorage.getItem('wslforward-rules-view')
const viewMode = ref<ViewMode>(storedRulesView === 'card'
  ? 'card'
  : 'list')

function setViewMode(mode: ViewMode) {
  viewMode.value = mode
  localStorage.setItem('wslforward-rules-view', mode)
}

function toggleSort(column: RuleSortBy) {
  if (sortBy.value === column) {
    sortDir.value = sortDir.value === 'asc'
      ? 'desc'
      : 'asc'
  }
  else {
    sortBy.value = column
    sortDir.value = 'asc'
  }
}

function cycleSortPill() {
  if (sortBy.value === 'listen_port' && sortDir.value === 'asc') {
    sortDir.value = 'desc'
  }
  else if (sortBy.value === 'listen_port' && sortDir.value === 'desc') {
    sortBy.value = 'status'
    sortDir.value = 'asc'
  }
  else {
    sortBy.value = 'listen_port'
    sortDir.value = 'asc'
  }
}

const sortPillLabel = computed(() => {
  if (sortBy.value === 'status')
    return t.value.sortStatusFirst
  return sortDir.value === 'asc'
    ? t.value.sortPortAsc
    : t.value.sortPortDesc
})

function sortIconFor(column: RuleSortBy): string {
  if (sortBy.value !== column)
    return 'i-material-symbols-unfold-more-rounded opacity-45'
  return sortDir.value === 'asc'
    ? 'i-material-symbols-arrow-upward-rounded text-md-primary'
    : 'i-material-symbols-arrow-downward-rounded text-md-primary'
}

function healthScore(rule: PortProxyRule): number {
  if (rule.win_open && rule.wsl_running)
    return 3
  if (rule.win_open)
    return 2
  if (rule.wsl_running)
    return 1
  return 0
}

function ruleKey(rule: PortProxyRule): string {
  return `${rule.transport}:${rule.listen_addr}:${rule.listen_port}`
}

function isOutdated(rule: PortProxyRule): boolean {
  const ip = store.wslIp.value.trim()
  return Boolean(ip && rule.transport === 'netsh' && rule.connect_addr !== ip)
}

function isConflict(rule: PortProxyRule): boolean {
  return rule.win_state === 'port_conflict' || rule.in_excluded_range
}

const activeCount = computed(() => store.rules.value.filter(r => r.win_open && r.wsl_running).length)
const lanCount = computed(() => store.rules.value.filter(r => r.firewall_open).length)
const pinnedCount = computed(() => store.rules.value.filter(r => r.pinned).length)

const filteredRules = computed(() => {
  const q = store.rulesSearchQuery.value.trim().toLowerCase()
  const filtered = store.rules.value.filter((r) => {
    if (filterMode.value === 'pinned' && !r.pinned)
      return false
    if (filterMode.value === 'active' && !(r.win_open && r.wsl_running))
      return false
    if (filterMode.value === 'lan' && !r.firewall_open)
      return false
    if (filterMode.value === 'outdated' && !isOutdated(r))
      return false
    if (filterMode.value === 'auto' && r.source !== 'auto')
      return false
    if (filterMode.value === 'manual' && r.source !== 'manual')
      return false
    if (filterMode.value === 'conflict' && !isConflict(r))
      return false
    if (!q)
      return true
    const dockerNames = r.docker_matches.map(d => d.name.toLowerCase()).join(' ')
    return (
      r.listen_addr.toLowerCase().includes(q)
      || r.listen_port.includes(q)
      || r.connect_addr.toLowerCase().includes(q)
      || r.connect_port.includes(q)
      || dockerNames.includes(q)
    )
  })

  return [...filtered].sort((a, b) => {
    if (a.pinned !== b.pinned) {
      return a.pinned
        ? -1
        : 1
    }
    const dir = sortDir.value === 'asc'
      ? 1
      : -1
    if (sortBy.value === 'status') {
      const scoreDiff = (healthScore(b) - healthScore(a)) * dir
      if (scoreDiff !== 0)
        return scoreDiff
    }
    const lpDiff = (Number(a.listen_port) || 0) - (Number(b.listen_port) || 0)
    if (lpDiff !== 0) {
      return sortBy.value === 'listen_port'
        ? lpDiff * dir
        : lpDiff
    }
    const cpDiff = (Number(a.connect_port) || 0) - (Number(b.connect_port) || 0)
    if (cpDiff !== 0) {
      return sortBy.value === 'listen_port'
        ? cpDiff * dir
        : cpDiff
    }
    return a.listen_addr.localeCompare(b.listen_addr)
  })
})

const displayRows = computed<DisplayRow[]>(() => {
  const list = filteredRules.value
  if (!foldConsecutive.value || sortBy.value !== 'listen_port' || sortDir.value !== 'asc') {
    return list.map(rule => ({
      kind: 'single',
      id: ruleKey(rule),
      rule,
    }))
  }

  const rows: DisplayRow[] = []
  let i = 0
  while (i < list.length) {
    const first = list[i]
    if (first.transport !== 'netsh' || first.pinned) {
      rows.push({
        kind: 'single',
        id: ruleKey(first),
        rule: first,
      })
      i++
      continue
    }
    const run: PortProxyRule[] = [first]
    let j = i + 1
    while (j < list.length) {
      const prev = run[run.length - 1]
      const cur = list[j]
      if (
        cur.transport === 'netsh'
        && !cur.pinned
        && cur.listen_addr === prev.listen_addr
        && cur.connect_addr === prev.connect_addr
        && cur.source === prev.source
        && Number(cur.listen_port) === Number(prev.listen_port) + 1
        && Number(cur.connect_port) === Number(prev.connect_port) + 1
      ) {
        run.push(cur)
        j++
      }
      else {
        break
      }
    }

    if (run.length >= 3) {
      const last = run[run.length - 1]
      const id = `grp:${first.source}:${first.listen_addr}:${first.listen_port}-${last.listen_port}`
      rows.push({
        kind: 'group',
        id,
        listen_addr: first.listen_addr,
        connect_addr: first.connect_addr,
        start_listen_port: Number(first.listen_port),
        end_listen_port: Number(last.listen_port),
        start_connect_port: Number(first.connect_port),
        end_connect_port: Number(last.connect_port),
        source: first.source,
        items: run,
      })
      i = j
    }
    else {
      for (const r of run) {
        rows.push({
          kind: 'single',
          id: ruleKey(r),
          rule: r,
        })
      }
      i = j
    }
  }
  return rows
})

watch(() => store.rules.value, (nextRules) => {
  const existing = new Set(nextRules.map(ruleKey))
  const cleaned = new Set<string>()
  for (const k of selectedKeys.value) {
    if (existing.has(k))
      cleaned.add(k)
  }
  selectedKeys.value = cleaned
})

const allFilteredSelected = computed(() =>
  filteredRules.value.length > 0 && filteredRules.value.every(r => selectedKeys.value.has(ruleKey(r))),
)

function toggleSelectAll() {
  const next = new Set(selectedKeys.value)
  if (allFilteredSelected.value) {
    for (const r of filteredRules.value)
      next.delete(ruleKey(r))
  }
  else {
    for (const r of filteredRules.value)
      next.add(ruleKey(r))
  }
  selectedKeys.value = next
}

function toggleRow(rule: PortProxyRule) {
  const key = ruleKey(rule)
  const next = new Set(selectedKeys.value)
  if (next.has(key))
    next.delete(key)
  else
    next.add(key)
  selectedKeys.value = next
}

function toggleGroupExpand(id: string) {
  const next = new Set(expandedGroups.value)
  if (next.has(id))
    next.delete(id)
  else
    next.add(id)
  expandedGroups.value = next
}

function toggleGroupSelection(grp: RuleGroupRow) {
  const next = new Set(selectedKeys.value)
  const allSelected = grp.items.every(r => next.has(ruleKey(r)))
  for (const r of grp.items) {
    if (allSelected)
      next.delete(ruleKey(r))
    else
      next.add(ruleKey(r))
  }
  selectedKeys.value = next
}

function isGroupSelected(grp: RuleGroupRow): boolean {
  return grp.items.every(r => selectedKeys.value.has(ruleKey(r)))
}

function groupAllLanOpen(grp: RuleGroupRow): boolean {
  return grp.items.every(r => r.firewall_open)
}

function groupHasOutdated(grp: RuleGroupRow): boolean {
  return grp.items.some(isOutdated)
}

async function toggleGroupFirewall(grp: RuleGroupRow) {
  const open = !groupAllLanOpen(grp)
  const ports = grp.items.map(r => Number(r.listen_port))
  await store.toggleFirewallBatch(ports, open, `fw-grp:${grp.id}`)
}

const selectedRulesList = computed(() =>
  store.rules.value.filter(r => selectedKeys.value.has(ruleKey(r))),
)

async function handleDeleteSelected() {
  const targets = selectedRulesList.value
  await store.deleteRules(targets)
  selectedKeys.value = new Set()
}

function copyEndpoint(rule: PortProxyRule) {
  const host = rule.listen_addr === '0.0.0.0' || rule.listen_addr === '*'
    ? 'localhost'
    : rule.listen_addr
  copy(`${host}:${rule.listen_port}`)
  const k = ruleKey(rule)
  copiedRuleKey.value = k
  window.setTimeout(() => {
    if (copiedRuleKey.value === k)
      copiedRuleKey.value = ''
  }, 1500)
}

function resetFilters() {
  store.rulesSearchQuery.value = ''
  filterMode.value = 'all'
}
</script>

<template>
  <section class="p-5 flex flex-col gap-4 h-full overflow-hidden">
    <div class="flex shrink-0 flex-wrap gap-3 items-start justify-between">
      <div>
        <h1 class="text-[20px] text-md-on-surface tracking-tight font-semibold m-0">
          {{ t.rulesTitle }}
        </h1>
        <p class="text-[12px] text-md-on-surface-variant m-0 mt-0.5">
          {{ t.rulesSubtitle }}
        </p>
      </div>

      <div class="flex flex-wrap gap-2 items-center">
        <div class="px-3 py-1.5 rounded-xl bg-md-surface-low flex gap-2 items-center">
          <span class="text-[11px] text-md-on-surface-variant">{{ t.kpiTotal }}</span>
          <span class="text-[13px] text-md-on-surface font-semibold tabular-nums">{{ store.rules.value.length }}</span>
        </div>
        <div class="px-3 py-1.5 rounded-xl bg-md-success-container/60 flex gap-2 items-center">
          <span class="text-[11px] text-md-on-success-container">{{ t.kpiActive }}</span>
          <span class="text-[13px] text-md-on-success-container font-semibold tabular-nums">{{ activeCount }}</span>
        </div>
        <div class="px-3 py-1.5 rounded-xl bg-md-primary-container/60 flex gap-2 items-center">
          <span class="text-[11px] text-md-on-primary-container">{{ t.kpiLan }}</span>
          <span class="text-[13px] text-md-on-primary-container font-semibold tabular-nums">{{ lanCount }}</span>
        </div>
        <div
          v-if="store.idleRules.value.length > 0"
          class="px-3 py-1.5 rounded-xl bg-md-surface-container flex gap-2 items-center"
        >
          <span class="text-[11px] text-md-on-surface-variant">{{ t.kpiIdle }}</span>
          <span class="text-[13px] text-md-on-surface font-semibold tabular-nums">{{ store.idleRules.value.length }}</span>
        </div>
        <div
          v-if="store.outdatedRules.value.length > 0"
          class="px-3 py-1.5 rounded-xl bg-md-warning-container flex gap-2 items-center"
        >
          <span class="text-[11px] text-md-on-warning-container">{{ t.kpiOutdated }}</span>
          <span class="text-[13px] text-md-on-warning-container font-semibold tabular-nums">{{ store.outdatedRules.value.length }}</span>
        </div>
      </div>
    </div>

    <div class="flex shrink-0 flex-wrap gap-2.5 items-center justify-between">
      <div class="flex flex-wrap gap-2 items-center">
        <div class="relative">
          <span class="i-material-symbols-search-rounded text-[17px] text-md-on-surface-variant pointer-events-none left-3 top-1/2 absolute -translate-y-1/2" />
          <input
            v-model="store.rulesSearchQuery.value"
            :placeholder="t.searchRulesPlaceholder"
            class="text-[12px] text-md-on-surface pl-9 pr-8 outline-none border border-transparent rounded-full bg-md-surface-low h-9 w-56 transition-all placeholder:text-md-on-surface-variant/70 focus:border-md-primary focus:bg-md-surface-lowest"
          >
          <button
            v-if="store.rulesSearchQuery.value"
            type="button"
            class="text-md-on-surface-variant cursor-pointer right-2 top-1/2 absolute hover:text-md-on-surface -translate-y-1/2"
            @click="store.rulesSearchQuery.value = ''"
          >
            <span class="i-material-symbols-close-rounded text-[15px]" />
          </button>
        </div>

        <div class="flex flex-wrap gap-1.5 items-center">
          <button
            v-for="tab in ([
              ['all', t.filterAll],
              ['active', t.filterActive],
              ['lan', t.filterLan],
              ['auto', t.filterAuto],
              ['manual', t.filterManual],
              ['conflict', t.filterConflict],
            ] as [FilterMode, string][])"
            :key="tab[0]"
            type="button"
            class="text-[12px] font-medium px-3 rounded-full h-8 cursor-pointer transition-colors"
            :class="filterMode === tab[0]
              ? 'bg-md-secondary-container text-md-on-secondary-container'
              : 'border border-md-outline-variant text-md-on-surface-variant hover:bg-md-on-surface/5'"
            @click="filterMode = tab[0]"
          >
            {{ tab[1] }}
          </button>
          <button
            v-if="pinnedCount > 0 || filterMode === 'pinned'"
            type="button"
            class="text-[12px] font-medium px-3 rounded-full h-8 cursor-pointer transition-colors"
            :class="filterMode === 'pinned'
              ? 'bg-md-primary text-md-on-primary'
              : 'border border-md-outline-variant text-md-on-surface-variant hover:bg-md-on-surface/5'"
            @click="filterMode = 'pinned'"
          >
            {{ t.filterPinnedRules }} ({{ pinnedCount }})
          </button>
          <button
            v-if="store.outdatedRules.value.length > 0"
            type="button"
            class="text-[12px] font-medium px-3 rounded-full h-8 cursor-pointer transition-colors"
            :class="filterMode === 'outdated'
              ? 'bg-md-warning-container text-md-on-warning-container'
              : 'border border-md-warning/50 text-md-warning hover:bg-md-warning/8'"
            @click="filterMode = 'outdated'"
          >
            {{ t.filterOutdated }} ({{ store.outdatedRules.value.length }})
          </button>
        </div>
      </div>

      <div class="flex flex-wrap gap-2 items-center">
        <button
          v-if="viewMode === 'card' && filteredRules.length > 0"
          type="button"
          class="text-[11px] font-medium px-2.5 border border-md-outline-variant/70 rounded-full inline-flex gap-1.5 h-8 cursor-pointer transition-colors items-center hover:bg-md-on-surface/5"
          @click="toggleSelectAll"
        >
          <input
            type="checkbox"
            :checked="allFilteredSelected"
            class="accent-md-primary rounded h-3.5 w-3.5 pointer-events-none"
            tabindex="-1"
          >
          <span>{{ t.selectAll }}</span>
        </button>

        <div class="p-0.5 border border-md-outline-variant/50 rounded-full bg-md-surface-low inline-flex">
          <button
            type="button"
            class="text-[11px] font-medium px-2.5 rounded-full inline-flex gap-1 h-7 cursor-pointer transition-all items-center"
            :class="viewMode === 'card' ? 'bg-md-surface-lowest text-md-on-surface shadow-xs' : 'text-md-on-surface-variant hover:text-md-on-surface'"
            @click="setViewMode('card')"
          >
            <span class="i-material-symbols-grid-view-rounded text-[15px]" />
            <span>{{ t.viewCard }}</span>
          </button>
          <button
            type="button"
            class="text-[11px] font-medium px-2.5 rounded-full inline-flex gap-1 h-7 cursor-pointer transition-all items-center"
            :class="viewMode === 'list' ? 'bg-md-surface-lowest text-md-on-surface shadow-xs' : 'text-md-on-surface-variant hover:text-md-on-surface'"
            @click="setViewMode('list')"
          >
            <span class="i-material-symbols-view-list-rounded text-[15px]" />
            <span>{{ t.viewList }}</span>
          </button>
        </div>

        <button
          type="button"
          class="text-[12px] font-medium px-3 rounded-full inline-flex gap-1.5 h-8 cursor-pointer transition-colors items-center"
          :class="foldConsecutive
            ? 'bg-md-secondary-container text-md-on-secondary-container'
            : 'border border-md-outline-variant text-md-on-surface-variant hover:bg-md-on-surface/5'"
          @click="foldConsecutive = !foldConsecutive"
        >
          <span class="i-material-symbols-unfold-less-rounded text-[15px]" />
          <span>{{ t.groupConsecutive }}</span>
        </button>

        <button
          type="button"
          class="text-[12px] text-md-on-surface-variant font-medium px-3 border border-md-outline-variant rounded-full inline-flex gap-1.5 h-8 cursor-pointer transition-colors items-center hover:text-md-on-surface hover:bg-md-on-surface/5"
          @click="cycleSortPill"
        >
          <span class="i-material-symbols-swap-vert-rounded text-[15px]" />
          <span>{{ sortPillLabel }}</span>
        </button>

        <button
          v-if="store.idleRules.value.length > 0"
          type="button"
          class="m3-btn-outlined px-3 h-8"
          :disabled="!store.adminStatus.value || store.isBusy('cleanupIdle')"
          @click="store.cleanupIdleRules()"
        >
          <span
            class="text-[15px]"
            :class="store.isBusy('cleanupIdle') ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-cleaning-services-rounded'"
          />
          <span>{{ t.cleanupIdleRules }} ({{ store.idleRules.value.length }})</span>
        </button>

        <button
          v-if="store.outdatedRules.value.length > 0"
          type="button"
          class="m3-btn-tonal px-3 h-8"
          :disabled="!store.adminStatus.value || store.isBusy('syncAll')"
          @click="store.syncRulesToWslIp()"
        >
          <span
            class="text-[15px]"
            :class="store.isBusy('syncAll') ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-sync-rounded'"
          />
          <span>{{ t.syncRule }} ({{ store.outdatedRules.value.length }})</span>
        </button>

        <template v-if="selectedKeys.size > 0">
          <button
            type="button"
            class="m3-btn-text h-8"
            @click="selectedKeys = new Set()"
          >
            {{ t.clearSelection }}
          </button>
          <button
            type="button"
            class="m3-btn-danger px-3.5 h-8"
            :disabled="!store.adminStatus.value || store.isBusy('deleteSelected')"
            @click="handleDeleteSelected"
          >
            <span
              class="text-[15px]"
              :class="store.isBusy('deleteSelected') ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-delete-outline-rounded'"
            />
            <span>{{ t.deleteSelected }} ({{ selectedKeys.size }})</span>
          </button>
        </template>
      </div>
    </div>

    <div v-if="store.rules.value.length === 0" class="p-8 text-center m3-card flex flex-1 flex-col items-center justify-center">
      <div class="text-md-primary mb-3 rounded-2xl bg-md-primary-container/60 flex h-14 w-14 items-center justify-center">
        <span class="i-material-symbols-swap-horiz-rounded text-3xl" />
      </div>
      <h2 class="text-[15px] text-md-on-surface font-semibold m-0">
        {{ t.emptyRulesTitle }}
      </h2>
      <p class="text-[12px] text-md-on-surface-variant leading-relaxed m-0 mt-1 max-w-sm">
        {{ t.emptyRulesDesc }}
      </p>
      <div class="mt-4 flex gap-2 items-center">
        <button
          type="button"
          class="m3-btn-filled"
          :disabled="!store.adminStatus.value"
          @click="emit('openAddRule')"
        >
          <span class="i-material-symbols-add-rounded text-[16px]" />
          <span>{{ t.newRule }}</span>
        </button>
        <button
          type="button"
          class="m3-btn-outlined"
          @click="store.activeNav.value = 'services'"
        >
          <span class="i-material-symbols-hub-rounded text-[16px]" />
          <span>{{ t.viewServices }}</span>
        </button>
      </div>
    </div>

    <div v-else-if="filteredRules.length === 0" class="p-8 text-center m3-card flex flex-1 flex-col items-center justify-center">
      <span class="i-material-symbols-filter-list-off-rounded text-3xl text-md-on-surface-variant/60 mb-2" />
      <p class="text-[13px] text-md-on-surface-variant m-0">
        {{ t.noMatchingRules }}
      </p>
      <button
        type="button"
        class="m3-btn-text text-md-primary mt-2"
        @click="resetFilters"
      >
        {{ t.clearFilters }}
      </button>
    </div>

    <div v-else-if="viewMode === 'list'" class="m3-card flex flex-1 flex-col min-h-0 overflow-hidden">
      <div class="flex-1 overflow-y-auto">
        <table class="text-[12px] text-left w-full border-collapse">
          <thead class="bg-md-surface-low/95 top-0 sticky z-10 backdrop-blur-sm">
            <tr class="text-[11px] text-md-on-surface-variant tracking-wide font-semibold border-b border-md-outline-variant/60 uppercase">
              <th class="px-4 py-2.5 w-10">
                <input
                  type="checkbox"
                  :checked="allFilteredSelected"
                  class="accent-md-primary rounded h-4 w-4 cursor-pointer"
                  @change="toggleSelectAll"
                >
              </th>
              <th class="px-3 py-2.5">
                <button
                  type="button"
                  class="text-md-on-surface-variant font-semibold inline-flex gap-1 cursor-pointer uppercase items-center hover:text-md-on-surface"
                  @click="toggleSort('listen_port')"
                >
                  <span>{{ t.colEndpoint }}</span>
                  <span :class="sortIconFor('listen_port')" class="text-[14px]" />
                </button>
              </th>
              <th class="px-3 py-2.5">
                <button
                  type="button"
                  class="text-md-on-surface-variant font-semibold inline-flex gap-1 cursor-pointer uppercase items-center hover:text-md-on-surface"
                  @click="toggleSort('status')"
                >
                  <span>{{ t.colStatus }}</span>
                  <span :class="sortIconFor('status')" class="text-[14px]" />
                </button>
              </th>
              <th class="px-3 py-2.5 whitespace-nowrap">
                {{ t.colLan }}
              </th>
              <th class="px-3 py-2.5 whitespace-nowrap">
                {{ t.colDocker }}
              </th>
              <th class="px-4 py-2.5 text-right w-36 whitespace-nowrap">
                {{ t.colActions }}
              </th>
            </tr>
          </thead>

          <tbody>
            <template v-for="row in displayRows" :key="row.id">
              <template v-if="row.kind === 'group'">
                <tr
                  class="border-b border-md-outline-variant/45 bg-md-surface-low/40 cursor-pointer transition-colors hover:bg-md-surface-low/90"
                  @click="toggleGroupExpand(row.id)"
                >
                  <td class="px-4 py-3" @click.stop>
                    <input
                      type="checkbox"
                      :checked="isGroupSelected(row)"
                      class="accent-md-primary rounded h-4 w-4 cursor-pointer"
                      @change="toggleGroupSelection(row)"
                    >
                  </td>

                  <td class="px-3 py-3">
                    <div class="text-[12px] font-mono flex flex-wrap gap-1.5 items-center">
                      <span
                        class="text-[15px] text-md-on-surface-variant transition-transform"
                        :class="expandedGroups.has(row.id) ? 'i-material-symbols-expand-more-rounded' : 'i-material-symbols-chevron-right-rounded'"
                      />
                      <span class="text-md-on-surface-variant">{{ row.listen_addr }}</span>
                      <span class="text-md-on-primary-container font-semibold px-2 py-0.5 rounded-md bg-md-primary-container">
                        :{{ row.start_listen_port }}-{{ row.end_listen_port }}
                      </span>
                      <span class="i-material-symbols-arrow-right-alt-rounded text-[16px] text-md-on-surface-variant/70" />
                      <span class="text-md-on-surface-variant">{{ row.connect_addr }}</span>
                      <span class="text-md-on-surface font-semibold px-2 py-0.5 rounded-md bg-md-surface-container">
                        :{{ row.start_connect_port }}-{{ row.end_connect_port }}
                      </span>
                      <span class="text-[10px] text-md-on-secondary-container font-sans font-semibold px-2 py-0.5 rounded-full bg-md-secondary-container">
                        {{ formatMsg(t.portsBadge, { n: row.items.length }) }}
                      </span>
                    </div>
                  </td>

                  <td class="px-3 py-3">
                    <div class="flex flex-wrap gap-1.5 items-center">
                      <span class="text-[10px] text-md-on-success-container font-semibold px-2 py-0.5 rounded-full bg-md-success-container">
                        {{ t.statusWin }} {{ row.items.filter(r => r.win_open).length }}/{{ row.items.length }}
                      </span>
                      <span class="text-[10px] text-md-on-surface-variant font-semibold px-2 py-0.5 rounded-full bg-md-surface-container">
                        {{ t.statusWsl }} {{ row.items.filter(r => r.wsl_running).length }}/{{ row.items.length }}
                      </span>
                    </div>
                  </td>

                  <td class="px-3 py-3" @click.stop>
                    <div class="flex gap-2 items-center">
                      <M3Switch
                        :model-value="groupAllLanOpen(row)"
                        :disabled="!store.adminStatus.value"
                        :loading="store.isBusy(`fw-grp:${row.id}`)"
                        :aria-label="t.allowLan"
                        @toggle="toggleGroupFirewall(row)"
                      />
                      <span class="text-[11px] text-md-on-surface-variant font-medium">
                        {{ row.items.filter(r => r.firewall_open).length }}/{{ row.items.length }}
                      </span>
                    </div>
                  </td>

                  <td class="px-3 py-3">
                    <span class="text-[11px] text-md-on-surface-variant font-medium">
                      {{ row.source === 'auto' ? 'Auto' : 'Manual' }}
                    </span>
                  </td>

                  <td class="px-4 py-3 text-right" @click.stop>
                    <div class="inline-flex gap-1 items-center justify-end">
                      <button
                        v-if="groupHasOutdated(row)"
                        type="button"
                        class="text-[11px] text-md-on-warning-container font-semibold px-2.5 rounded-full bg-md-warning-container inline-flex gap-1 h-7 cursor-pointer items-center disabled:opacity-40"
                        :disabled="!store.adminStatus.value"
                        @click="store.syncRulesToWslIp(row.items)"
                      >
                        <span class="i-material-symbols-sync-rounded text-[13px]" />
                        <span>{{ t.syncRule }}</span>
                      </button>

                      <button
                        type="button"
                        class="m3-icon-btn h-7 w-7 hover:text-md-on-error-container hover:bg-md-error-container"
                        :title="t.deleteSelected"
                        :disabled="!store.adminStatus.value || store.isBusy('deleteSelected')"
                        @click="store.deleteRules(row.items)"
                      >
                        <span class="i-material-symbols-delete-outline-rounded text-[16px]" />
                      </button>
                    </div>
                  </td>
                </tr>

                <template v-if="expandedGroups.has(row.id)">
                  <tr
                    v-for="rule in row.items"
                    :key="ruleKey(rule)"
                    class="group border-b border-md-outline-variant/25 bg-md-surface-lowest cursor-pointer transition-colors hover:bg-md-surface-low/50"
                    @click="toggleRow(rule)"
                  >
                    <td class="py-2.5 pl-8 pr-4" @click.stop>
                      <input
                        type="checkbox"
                        :checked="selectedKeys.has(ruleKey(rule))"
                        class="accent-md-primary rounded h-3.5 w-3.5 cursor-pointer"
                        @change="toggleRow(rule)"
                      >
                    </td>
                    <td class="px-3 py-2.5">
                      <div class="text-[12px] font-mono flex gap-1.5 items-center">
                        <span class="text-md-on-surface-variant">{{ rule.listen_addr }}</span>
                        <span class="text-md-on-primary-container font-semibold px-1.5 py-0.5 rounded-md bg-md-primary-container">
                          :{{ rule.listen_port }}
                        </span>
                        <span class="i-material-symbols-arrow-right-alt-rounded text-[15px] text-md-on-surface-variant/70" />
                        <span class="text-md-on-surface-variant">{{ rule.connect_addr }}</span>
                        <span class="text-md-on-surface font-semibold px-1.5 py-0.5 rounded-md bg-md-surface-container">
                          :{{ rule.connect_port }}
                        </span>
                      </div>
                    </td>
                    <td class="px-3 py-2.5">
                      <div class="flex flex-wrap gap-1.5 items-center">
                        <span
                          class="text-[10px] font-semibold px-2 py-0.5 rounded-full"
                          :class="rule.win_state === 'listening'
                            ? 'bg-md-success-container text-md-on-success-container'
                            : rule.win_state === 'port_conflict'
                              ? 'bg-md-warning-container text-md-on-warning-container'
                              : 'bg-md-error-container text-md-on-error-container'"
                        >
                          {{ t.statusWin }} · {{ rule.win_state === 'listening' ? t.statusOpen : rule.win_state === 'port_conflict' ? t.statusConflict : t.statusClosed }}
                        </span>
                        <span
                          class="text-[10px] font-semibold px-2 py-0.5 rounded-full"
                          :class="rule.wsl_running ? 'bg-md-success-container text-md-on-success-container' : 'bg-md-surface-container text-md-on-surface-variant'"
                        >
                          {{ t.statusWsl }} · {{ rule.wsl_running ? t.statusRunning : t.statusNot }}
                        </span>
                      </div>
                    </td>
                    <td class="px-3 py-2.5" @click.stop>
                      <M3Switch
                        :model-value="rule.firewall_open"
                        :disabled="!store.adminStatus.value"
                        :loading="store.isBusy(`firewall:${rule.listen_port}`)"
                        :aria-label="rule.firewall_open ? t.blockLan : t.allowLan"
                        @toggle="store.toggleFirewall(rule)"
                      />
                    </td>
                    <td class="px-3 py-2.5">
                      <span class="text-[11px] text-md-on-surface-variant">—</span>
                    </td>
                    <td class="px-4 py-2.5 text-right" @click.stop>
                      <div class="inline-flex gap-1 items-center justify-end">
                        <button
                          type="button"
                          class="m3-icon-btn h-7 w-7"
                          :title="t.editRule"
                          :disabled="!store.adminStatus.value"
                          @click="emit('openEditRule', rule)"
                        >
                          <span class="i-material-symbols-edit-rounded text-[15px]" />
                        </button>
                        <button
                          type="button"
                          class="m3-icon-btn h-7 w-7 hover:text-md-on-error-container hover:bg-md-error-container"
                          :title="t.deleteRule"
                          :disabled="!store.adminStatus.value || store.isBusy(`delete:${ruleKey(rule)}`)"
                          @click="store.deleteRule(rule)"
                        >
                          <span class="i-material-symbols-delete-outline-rounded text-[15px]" />
                        </button>
                      </div>
                    </td>
                  </tr>
                </template>
              </template>

              <tr
                v-else
                class="group border-b border-md-outline-variant/35 cursor-pointer transition-colors"
                :class="selectedKeys.has(ruleKey(row.rule))
                  ? 'bg-md-primary-container/35'
                  : 'hover:bg-md-surface-low/70'"
                @click="toggleRow(row.rule)"
              >
                <td class="px-4 py-3" @click.stop>
                  <input
                    type="checkbox"
                    :checked="selectedKeys.has(ruleKey(row.rule))"
                    class="accent-md-primary rounded h-4 w-4 cursor-pointer"
                    @change="toggleRow(row.rule)"
                  >
                </td>

                <td class="px-3 py-3">
                  <div class="text-[12px] font-mono flex flex-wrap gap-1.5 items-center">
                    <span class="text-md-on-surface-variant">{{ row.rule.listen_addr }}</span>
                    <span class="text-md-on-primary-container font-semibold px-1.5 py-0.5 rounded-md bg-md-primary-container">
                      :{{ row.rule.listen_port }}
                    </span>

                    <span class="i-material-symbols-arrow-right-alt-rounded text-[16px] text-md-on-surface-variant/70" />

                    <span
                      :class="isOutdated(row.rule) ? 'text-md-warning font-semibold' : 'text-md-on-surface-variant'"
                    >
                      {{ row.rule.connect_addr }}
                    </span>
                    <span class="text-md-on-surface font-semibold px-1.5 py-0.5 rounded-md bg-md-surface-container">
                      :{{ row.rule.connect_port }}
                    </span>

                    <button
                      v-if="row.rule.avoided_from !== null"
                      type="button"
                      class="text-[10px] text-md-on-warning-container font-sans font-semibold px-2 py-0.5 rounded-full bg-md-warning-container inline-flex gap-1 cursor-pointer items-center hover:brightness-95"
                      :title="row.rule.avoided_reason === 'excluded_range' ? formatMsg(t.avoidedByExcludedLabel, { port: row.rule.avoided_from }) : row.rule.avoided_reason === 'reserved_by_rule' ? formatMsg(t.avoidedByRuleLabel, { port: row.rule.avoided_from }) : row.rule.avoided_by_process && row.rule.avoided_by_pid !== null ? formatMsg(t.avoidedByProcessPidLabel, { port: row.rule.avoided_from, name: row.rule.avoided_by_process, pid: row.rule.avoided_by_pid }) : t.inspectOccupier"
                      @click.stop="row.rule.avoided_reason === 'excluded_range' ? store.inspectWindowsExcludedPort(row.rule.avoided_from) : store.inspectWindowsPort(row.rule.avoided_from)"
                    >
                      <span>{{ formatMsg(t.avoidedFrom, { from: row.rule.avoided_from, to: row.rule.listen_port }) }}</span>
                      <span v-if="row.rule.avoided_reason === 'excluded_range'" class="opacity-85">· {{ t.excludedRangeLabel }}</span>
                      <span v-else-if="row.rule.avoided_reason === 'reserved_by_rule'" class="opacity-85">· {{ formatMsg(t.avoidedByRuleLabel, { port: row.rule.avoided_from }) }}</span>
                      <span v-else-if="row.rule.avoided_by_process" class="opacity-85">· {{ row.rule.avoided_by_process }}</span>
                      <span v-if="row.rule.avoided_by_pid !== null || row.rule.avoided_reason === 'excluded_range'" class="i-material-symbols-open-in-new-rounded text-[11px]" />
                    </button>

                    <span
                      v-if="isOutdated(row.rule)"
                      class="text-[10px] text-md-on-warning-container font-sans font-semibold ml-1 px-2 py-0.5 rounded-full bg-md-warning-container inline-flex gap-1 items-center"
                    >
                      <span class="i-material-symbols-warning-rounded text-[12px]" />
                      {{ t.ipMismatch }}
                    </span>

                    <button
                      type="button"
                      class="m3-icon-btn opacity-0 h-6 w-6 group-hover:opacity-100"
                      :title="copiedRuleKey === ruleKey(row.rule) ? t.copied : t.copyIp"
                      @click.stop="copyEndpoint(row.rule)"
                    >
                      <span
                        class="text-[14px]"
                        :class="copiedRuleKey === ruleKey(row.rule) ? 'i-material-symbols-check-rounded text-md-success' : 'i-material-symbols-content-copy-rounded'"
                      />
                    </button>
                  </div>
                </td>

                <td class="px-3 py-3">
                  <div class="flex flex-wrap gap-1.5 items-center">
                    <button
                      v-if="row.rule.win_state === 'port_conflict'"
                      type="button"
                      class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container inline-flex gap-1 cursor-pointer whitespace-nowrap items-center hover:brightness-95"
                      :title="row.rule.conflict_pid !== null ? (row.rule.conflict_process ? formatMsg(t.conflictProcessPidLabel, { name: row.rule.conflict_process, pid: row.rule.conflict_pid }) : formatMsg(t.conflictPidLabel, { pid: row.rule.conflict_pid })) : ''"
                      @click.stop="store.inspectWindowsPort(Number(row.rule.listen_port))"
                    >
                      <span class="rounded-full bg-current h-1.5 w-1.5" />
                      {{
                        row.rule.conflict_process && row.rule.conflict_pid !== null
                          ? `${t.statusWin} · ${row.rule.conflict_process} (${row.rule.conflict_pid})`
                          : `${t.statusWin} · PID ${row.rule.conflict_pid}`
                      }}
                      <span class="i-material-symbols-open-in-new-rounded text-[11px]" />
                    </button>
                    <span
                      v-else
                      class="text-[10px] font-semibold px-2 py-0.5 rounded-full inline-flex gap-1 whitespace-nowrap items-center"
                      :class="row.rule.win_state === 'listening'
                        ? 'bg-md-success-container text-md-on-success-container'
                        : 'bg-md-error-container text-md-on-error-container'"
                      :title="row.rule.in_excluded_range ? t.excludedRangeLabel : ''"
                    >
                      <span class="rounded-full bg-current h-1.5 w-1.5" />
                      {{ t.statusWin }} · {{ row.rule.win_state === 'listening' ? t.statusOpen : t.statusClosed }}
                    </span>

                    <span
                      class="text-[10px] font-semibold px-2 py-0.5 rounded-full inline-flex gap-1 whitespace-nowrap items-center"
                      :class="row.rule.wsl_running
                        ? 'bg-md-success-container text-md-on-success-container'
                        : 'bg-md-surface-container text-md-on-surface-variant'"
                    >
                      <span class="rounded-full bg-current h-1.5 w-1.5" />
                      {{ t.statusWsl }} · {{ row.rule.wsl_running ? t.statusRunning : t.statusNot }}
                    </span>

                    <span
                      v-if="row.rule.in_excluded_range"
                      class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container"
                    >
                      {{ t.excludedRangeLabel }}
                    </span>
                  </div>
                </td>

                <td class="px-3 py-3 whitespace-nowrap" @click.stop>
                  <div class="flex gap-2 whitespace-nowrap items-center">
                    <M3Switch
                      :model-value="row.rule.firewall_open"
                      :disabled="!store.adminStatus.value || row.rule.transport === 'loopback_bridge'"
                      :loading="store.isBusy(`firewall:${row.rule.listen_port}`)"
                      :aria-label="row.rule.firewall_open ? t.blockLan : t.allowLan"
                      @toggle="store.toggleFirewall(row.rule)"
                    />
                    <span
                      class="text-[11px] font-medium whitespace-nowrap"
                      :class="row.rule.firewall_open ? 'text-md-success' : 'text-md-on-surface-variant'"
                    >
                      {{ row.rule.firewall_open ? t.lanAllowed : t.lanBlocked }}
                    </span>
                  </div>
                </td>

                <td class="px-3 py-3">
                  <div class="flex flex-wrap gap-1 items-center">
                    <span
                      v-if="row.rule.pinned"
                      class="text-[10px] text-md-on-primary-container font-semibold px-2 py-0.5 rounded-full bg-md-primary-container inline-flex gap-1 items-center"
                    >
                      <span class="i-material-symbols-keep-rounded text-[11px]" />
                      {{ t.pinnedBadge }}
                    </span>
                    <span
                      v-if="row.rule.source === 'auto'"
                      class="text-[10px] text-md-on-secondary-container font-semibold px-2 py-0.5 rounded-full bg-md-secondary-container"
                    >
                      Auto
                    </span>
                    <span
                      v-if="row.rule.transport === 'loopback_bridge'"
                      class="text-[10px] text-md-on-tertiary-container font-semibold px-2 py-0.5 rounded-full bg-md-tertiary-container"
                    >
                      127.0.0.1
                    </span>
                    <span
                      v-if="row.rule.pending_remove_in_secs !== null"
                      class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container"
                    >
                      {{ formatMsg(t.graceCountdown, { s: row.rule.pending_remove_in_secs }) }}
                    </span>
                    <span
                      v-for="dm in row.rule.docker_matches"
                      :key="`${dm.name}:${dm.host_port}`"
                      class="text-[10px] text-md-on-tertiary-container font-semibold px-2 py-0.5 rounded-full bg-md-tertiary-container inline-flex gap-1 items-center"
                    >
                      <span class="i-material-symbols-deployed-code-rounded text-[11px]" />
                      {{ dm.name }}
                    </span>
                    <span
                      v-if="row.rule.source === 'manual' && row.rule.docker_matches.length === 0"
                      class="text-[11px] text-md-on-surface-variant/60"
                    >
                      Manual
                    </span>
                  </div>
                </td>

                <td class="px-4 py-3 text-right" @click.stop>
                  <div class="inline-flex gap-1 items-center justify-end">
                    <button
                      type="button"
                      class="m3-icon-btn h-7 w-7"
                      :title="t.editRule"
                      :disabled="!store.adminStatus.value"
                      @click="emit('openEditRule', row.rule)"
                    >
                      <span class="i-material-symbols-edit-rounded text-[15px]" />
                    </button>

                    <button
                      v-if="row.rule.transport === 'netsh'"
                      type="button"
                      class="m3-icon-btn h-7 w-7"
                      :class="row.rule.pinned ? 'text-md-primary bg-md-primary-container/60' : ''"
                      :title="row.rule.pinned ? t.unpinRule : t.pinRule"
                      :disabled="store.isBusy(`pin-rule:${row.rule.listen_addr}:${row.rule.listen_port}`)"
                      @click="store.togglePinRule(row.rule)"
                    >
                      <span
                        class="text-[15px]"
                        :class="row.rule.pinned ? 'i-material-symbols-keep-rounded' : 'i-material-symbols-keep-outline-rounded'"
                      />
                    </button>

                    <button
                      v-if="row.rule.source === 'auto' && row.rule.transport === 'netsh'"
                      type="button"
                      class="m3-icon-btn h-7 w-7"
                      :title="t.promoteToManual"
                      :disabled="!store.adminStatus.value"
                      @click="store.promoteAutoToManual(row.rule.listen_addr, Number(row.rule.listen_port))"
                    >
                      <span class="i-material-symbols-lock-rounded text-[15px]" />
                    </button>

                    <button
                      v-if="isOutdated(row.rule)"
                      type="button"
                      class="text-[11px] text-md-on-warning-container font-semibold px-2.5 rounded-full bg-md-warning-container inline-flex gap-1 h-7 cursor-pointer items-center disabled:opacity-40 hover:brightness-97"
                      :disabled="!store.adminStatus.value || store.isBusy(`sync:${ruleKey(row.rule)}`)"
                      :title="t.syncRule"
                      @click="store.syncRulesToWslIp([row.rule])"
                    >
                      <span
                        class="text-[13px]"
                        :class="store.isBusy(`sync:${ruleKey(row.rule)}`) ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-sync-rounded'"
                      />
                      <span>{{ t.syncRule }}</span>
                    </button>

                    <button
                      v-if="row.rule.transport === 'netsh'"
                      type="button"
                      class="m3-icon-btn h-7 w-7 hover:text-md-on-error-container hover:bg-md-error-container"
                      :title="t.deleteRule"
                      :disabled="!store.adminStatus.value || store.isBusy(`delete:${ruleKey(row.rule)}`)"
                      @click="store.deleteRule(row.rule)"
                    >
                      <span
                        class="text-[16px]"
                        :class="store.isBusy(`delete:${ruleKey(row.rule)}`) ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-delete-outline-rounded'"
                      />
                    </button>
                  </div>
                </td>
              </tr>
            </template>
          </tbody>
        </table>
      </div>
    </div>

    <div v-else class="pr-1 flex-1 gap-3 grid grid-cols-[repeat(auto-fill,minmax(320px,1fr))] content-start overflow-y-auto">
      <template v-for="row in displayRows" :key="row.id">
        <div
          v-if="row.kind === 'group'"
          class="p-4 m3-card flex flex-col gap-3 cursor-pointer transition-colors justify-between"
          :class="isGroupSelected(row) ? 'border-md-primary bg-md-primary-container/15' : 'hover:border-md-primary/40'"
          @click="toggleGroupSelection(row)"
        >
          <div class="flex flex-col gap-2.5">
            <div class="flex gap-2 items-center justify-between">
              <div class="text-[12px] font-mono flex flex-wrap gap-1.5 min-w-0 items-center">
                <input
                  type="checkbox"
                  :checked="isGroupSelected(row)"
                  class="accent-md-primary rounded shrink-0 h-4 w-4 cursor-pointer"
                  @click.stop
                  @change="toggleGroupSelection(row)"
                >
                <span class="text-md-on-surface-variant">{{ row.listen_addr }}</span>
                <span class="text-md-on-primary-container font-semibold px-2 py-0.5 rounded-md bg-md-primary-container">
                  :{{ row.start_listen_port }}-{{ row.end_listen_port }}
                </span>
                <span class="i-material-symbols-arrow-right-alt-rounded text-[15px] text-md-on-surface-variant/70" />
                <span class="text-md-on-surface-variant">{{ row.connect_addr }}</span>
                <span class="text-md-on-surface font-semibold px-2 py-0.5 rounded-md bg-md-surface-container">
                  :{{ row.start_connect_port }}-{{ row.end_connect_port }}
                </span>
              </div>

              <button
                type="button"
                class="m3-icon-btn shrink-0 h-7 w-7"
                @click.stop="toggleGroupExpand(row.id)"
              >
                <span
                  class="text-[17px]"
                  :class="expandedGroups.has(row.id) ? 'i-material-symbols-expand-less-rounded' : 'i-material-symbols-expand-more-rounded'"
                />
              </button>
            </div>

            <div class="flex flex-wrap gap-1.5 items-center">
              <span class="text-[10px] text-md-on-secondary-container font-semibold px-2 py-0.5 rounded-full bg-md-secondary-container">
                {{ formatMsg(t.portsBadge, { n: row.items.length }) }}
              </span>
              <span class="text-[10px] text-md-on-success-container font-semibold px-2 py-0.5 rounded-full bg-md-success-container">
                {{ t.statusWin }} {{ row.items.filter(r => r.win_open).length }}/{{ row.items.length }}
              </span>
              <span class="text-[10px] text-md-on-surface-variant font-semibold px-2 py-0.5 rounded-full bg-md-surface-container">
                {{ t.statusWsl }} {{ row.items.filter(r => r.wsl_running).length }}/{{ row.items.length }}
              </span>
              <span class="text-[10px] text-md-on-surface-variant font-medium px-2 py-0.5 rounded-full bg-md-surface-low">
                {{ row.source === 'auto' ? 'Auto' : 'Manual' }}
              </span>
            </div>

            <div
              v-if="expandedGroups.has(row.id)"
              class="pt-2 border-t border-md-outline-variant/40 flex flex-col gap-1.5 max-h-40 overflow-y-auto"
              @click.stop
            >
              <div
                v-for="rule in row.items"
                :key="ruleKey(rule)"
                class="text-[11px] font-mono px-2 py-1 rounded-lg bg-md-surface-low flex gap-2 items-center justify-between"
              >
                <div class="flex gap-1.5 items-center">
                  <span>:{{ rule.listen_port }} → :{{ rule.connect_port }}</span>
                  <span
                    class="text-[10px] font-sans px-1.5 py-0.2 rounded-full"
                    :class="rule.wsl_running ? 'bg-md-success-container text-md-on-success-container' : 'bg-md-surface-container text-md-on-surface-variant'"
                  >
                    {{ rule.wsl_running ? t.statusRunning : t.statusNot }}
                  </span>
                </div>
                <div class="flex gap-1 items-center">
                  <M3Switch
                    :model-value="rule.firewall_open"
                    :disabled="!store.adminStatus.value"
                    :loading="store.isBusy(`firewall:${rule.listen_port}`)"
                    :aria-label="rule.firewall_open ? t.blockLan : t.allowLan"
                    @toggle="store.toggleFirewall(rule)"
                  />
                  <button
                    type="button"
                    class="m3-icon-btn h-6 w-6"
                    :title="t.editRule"
                    :disabled="!store.adminStatus.value"
                    @click="emit('openEditRule', rule)"
                  >
                    <span class="i-material-symbols-edit-rounded text-[14px]" />
                  </button>
                  <button
                    type="button"
                    class="m3-icon-btn h-6 w-6 hover:text-md-on-error-container hover:bg-md-error-container"
                    :title="t.deleteRule"
                    :disabled="!store.adminStatus.value || store.isBusy(`delete:${ruleKey(rule)}`)"
                    @click="store.deleteRule(rule)"
                  >
                    <span class="i-material-symbols-delete-outline-rounded text-[14px]" />
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div class="pt-2.5 border-t border-md-outline-variant/40 flex gap-2 items-center justify-between" @click.stop>
            <div class="flex gap-2 items-center">
              <M3Switch
                :model-value="groupAllLanOpen(row)"
                :disabled="!store.adminStatus.value"
                :loading="store.isBusy(`fw-grp:${row.id}`)"
                :aria-label="t.allowLan"
                @toggle="toggleGroupFirewall(row)"
              />
              <span class="text-[11px] text-md-on-surface-variant font-medium">
                {{ t.colLan }} {{ row.items.filter(r => r.firewall_open).length }}/{{ row.items.length }}
              </span>
            </div>

            <div class="flex gap-1 items-center">
              <button
                v-if="groupHasOutdated(row)"
                type="button"
                class="text-[11px] text-md-on-warning-container font-semibold px-2.5 rounded-full bg-md-warning-container inline-flex gap-1 h-7 cursor-pointer items-center disabled:opacity-40"
                :disabled="!store.adminStatus.value"
                @click="store.syncRulesToWslIp(row.items)"
              >
                <span class="i-material-symbols-sync-rounded text-[13px]" />
                <span>{{ t.syncRule }}</span>
              </button>
              <button
                type="button"
                class="m3-icon-btn h-7 w-7 hover:text-md-on-error-container hover:bg-md-error-container"
                :title="t.deleteSelected"
                :disabled="!store.adminStatus.value || store.isBusy('deleteSelected')"
                @click="store.deleteRules(row.items)"
              >
                <span class="i-material-symbols-delete-outline-rounded text-[16px]" />
              </button>
            </div>
          </div>
        </div>

        <div
          v-else
          class="p-4 m3-card flex flex-col gap-3 cursor-pointer transition-colors justify-between"
          :class="selectedKeys.has(ruleKey(row.rule)) ? 'border-md-primary bg-md-primary-container/15' : 'hover:border-md-primary/40'"
          @click="toggleRow(row.rule)"
        >
          <div class="flex flex-col gap-2.5">
            <div class="flex gap-2 items-center justify-between">
              <div class="text-[12px] font-mono flex flex-wrap gap-1.5 min-w-0 items-center">
                <input
                  type="checkbox"
                  :checked="selectedKeys.has(ruleKey(row.rule))"
                  class="accent-md-primary rounded shrink-0 h-4 w-4 cursor-pointer"
                  @click.stop
                  @change="toggleRow(row.rule)"
                >
                <span class="text-md-on-surface-variant">{{ row.rule.listen_addr }}</span>
                <span class="text-md-on-primary-container font-semibold px-1.5 py-0.5 rounded-md bg-md-primary-container">
                  :{{ row.rule.listen_port }}
                </span>
                <span class="i-material-symbols-arrow-right-alt-rounded text-[15px] text-md-on-surface-variant/70" />
                <span :class="isOutdated(row.rule) ? 'text-md-warning font-semibold' : 'text-md-on-surface-variant'">
                  {{ row.rule.connect_addr }}
                </span>
                <span class="text-md-on-surface font-semibold px-1.5 py-0.5 rounded-md bg-md-surface-container">
                  :{{ row.rule.connect_port }}
                </span>
              </div>

              <button
                type="button"
                class="m3-icon-btn shrink-0 h-7 w-7"
                :title="copiedRuleKey === ruleKey(row.rule) ? t.copied : t.copyIp"
                @click.stop="copyEndpoint(row.rule)"
              >
                <span
                  class="text-[14px]"
                  :class="copiedRuleKey === ruleKey(row.rule) ? 'i-material-symbols-check-rounded text-md-success' : 'i-material-symbols-content-copy-rounded'"
                />
              </button>
            </div>

            <div class="flex flex-wrap gap-1.5 items-center">
              <button
                v-if="row.rule.win_state === 'port_conflict'"
                type="button"
                class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container inline-flex gap-1 cursor-pointer items-center hover:brightness-95"
                :title="row.rule.conflict_pid !== null ? (row.rule.conflict_process ? formatMsg(t.conflictProcessPidLabel, { name: row.rule.conflict_process, pid: row.rule.conflict_pid }) : formatMsg(t.conflictPidLabel, { pid: row.rule.conflict_pid })) : ''"
                @click.stop="store.inspectWindowsPort(Number(row.rule.listen_port))"
              >
                <span class="rounded-full bg-current h-1.5 w-1.5" />
                {{
                  row.rule.conflict_process && row.rule.conflict_pid !== null
                    ? `${t.statusWin} · ${row.rule.conflict_process} (${row.rule.conflict_pid})`
                    : `${t.statusWin} · PID ${row.rule.conflict_pid}`
                }}
                <span class="i-material-symbols-open-in-new-rounded text-[11px]" />
              </button>
              <span
                v-else
                class="text-[10px] font-semibold px-2 py-0.5 rounded-full inline-flex gap-1 items-center"
                :class="row.rule.win_state === 'listening'
                  ? 'bg-md-success-container text-md-on-success-container'
                  : 'bg-md-error-container text-md-on-error-container'"
              >
                <span class="rounded-full bg-current h-1.5 w-1.5" />
                {{ t.statusWin }} · {{ row.rule.win_state === 'listening' ? t.statusOpen : t.statusClosed }}
              </span>

              <span
                class="text-[10px] font-semibold px-2 py-0.5 rounded-full inline-flex gap-1 items-center"
                :class="row.rule.wsl_running
                  ? 'bg-md-success-container text-md-on-success-container'
                  : 'bg-md-surface-container text-md-on-surface-variant'"
              >
                <span class="rounded-full bg-current h-1.5 w-1.5" />
                {{ t.statusWsl }} · {{ row.rule.wsl_running ? t.statusRunning : t.statusNot }}
              </span>

              <span
                v-if="row.rule.pinned"
                class="text-[10px] text-md-on-primary-container font-semibold px-2 py-0.5 rounded-full bg-md-primary-container inline-flex gap-1 items-center"
              >
                <span class="i-material-symbols-keep-rounded text-[11px]" />
                {{ t.pinnedBadge }}
              </span>

              <span
                v-if="row.rule.source === 'auto'"
                class="text-[10px] text-md-on-secondary-container font-semibold px-2 py-0.5 rounded-full bg-md-secondary-container"
              >
                Auto
              </span>
              <span
                v-else
                class="text-[10px] text-md-on-surface-variant font-medium px-2 py-0.5 rounded-full bg-md-surface-low"
              >
                Manual
              </span>

              <span
                v-if="row.rule.transport === 'loopback_bridge'"
                class="text-[10px] text-md-on-tertiary-container font-semibold px-2 py-0.5 rounded-full bg-md-tertiary-container"
              >
                127.0.0.1
              </span>

              <button
                v-if="row.rule.avoided_from !== null"
                type="button"
                class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container inline-flex gap-1 cursor-pointer items-center hover:brightness-95"
                :title="row.rule.avoided_reason === 'excluded_range' ? formatMsg(t.avoidedByExcludedLabel, { port: row.rule.avoided_from }) : row.rule.avoided_reason === 'reserved_by_rule' ? formatMsg(t.avoidedByRuleLabel, { port: row.rule.avoided_from }) : row.rule.avoided_by_process && row.rule.avoided_by_pid !== null ? formatMsg(t.avoidedByProcessPidLabel, { port: row.rule.avoided_from, name: row.rule.avoided_by_process, pid: row.rule.avoided_by_pid }) : t.inspectOccupier"
                @click.stop="row.rule.avoided_reason === 'excluded_range' ? store.inspectWindowsExcludedPort(row.rule.avoided_from) : store.inspectWindowsPort(row.rule.avoided_from)"
              >
                <span>{{ formatMsg(t.avoidedFrom, { from: row.rule.avoided_from, to: row.rule.listen_port }) }}</span>
                <span v-if="row.rule.avoided_reason === 'excluded_range'" class="opacity-85">· {{ t.excludedRangeLabel }}</span>
                <span v-else-if="row.rule.avoided_reason === 'reserved_by_rule'" class="opacity-85">· {{ formatMsg(t.avoidedByRuleLabel, { port: row.rule.avoided_from }) }}</span>
                <span v-else-if="row.rule.avoided_by_process" class="opacity-85">· {{ row.rule.avoided_by_process }}</span>
                <span v-if="row.rule.avoided_by_pid !== null || row.rule.avoided_reason === 'excluded_range'" class="i-material-symbols-open-in-new-rounded text-[11px]" />
              </button>

              <span
                v-if="isOutdated(row.rule)"
                class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container inline-flex gap-1 items-center"
              >
                <span class="i-material-symbols-warning-rounded text-[12px]" />
                {{ t.ipMismatch }}
              </span>

              <span
                v-if="row.rule.in_excluded_range"
                class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container"
              >
                {{ t.excludedRangeLabel }}
              </span>

              <span
                v-if="row.rule.pending_remove_in_secs !== null"
                class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container"
              >
                {{ formatMsg(t.graceCountdown, { s: row.rule.pending_remove_in_secs }) }}
              </span>

              <span
                v-for="dm in row.rule.docker_matches"
                :key="`${dm.name}:${dm.host_port}`"
                class="text-[10px] text-md-on-tertiary-container font-semibold px-2 py-0.5 rounded-full bg-md-tertiary-container inline-flex gap-1 items-center"
              >
                <span class="i-material-symbols-deployed-code-rounded text-[11px]" />
                {{ dm.name }}
              </span>
            </div>
          </div>

          <div class="pt-2.5 border-t border-md-outline-variant/40 flex gap-2 items-center justify-between" @click.stop>
            <div class="flex gap-2 items-center">
              <M3Switch
                :model-value="row.rule.firewall_open"
                :disabled="!store.adminStatus.value || row.rule.transport === 'loopback_bridge'"
                :loading="store.isBusy(`firewall:${row.rule.listen_port}`)"
                :aria-label="row.rule.firewall_open ? t.blockLan : t.allowLan"
                @toggle="store.toggleFirewall(row.rule)"
              />
              <span
                class="text-[11px] font-medium"
                :class="row.rule.firewall_open ? 'text-md-success' : 'text-md-on-surface-variant'"
              >
                {{ row.rule.firewall_open ? t.lanAllowed : t.lanBlocked }}
              </span>
            </div>

            <div class="flex gap-1 items-center">
              <button
                type="button"
                class="m3-icon-btn h-7 w-7"
                :title="t.editRule"
                :disabled="!store.adminStatus.value"
                @click="emit('openEditRule', row.rule)"
              >
                <span class="i-material-symbols-edit-rounded text-[15px]" />
              </button>

              <button
                v-if="row.rule.transport === 'netsh'"
                type="button"
                class="m3-icon-btn h-7 w-7"
                :class="row.rule.pinned ? 'text-md-primary bg-md-primary-container/60' : ''"
                :title="row.rule.pinned ? t.unpinRule : t.pinRule"
                :disabled="store.isBusy(`pin-rule:${row.rule.listen_addr}:${row.rule.listen_port}`)"
                @click="store.togglePinRule(row.rule)"
              >
                <span
                  class="text-[15px]"
                  :class="row.rule.pinned ? 'i-material-symbols-keep-rounded' : 'i-material-symbols-keep-outline-rounded'"
                />
              </button>

              <button
                v-if="row.rule.source === 'auto' && row.rule.transport === 'netsh'"
                type="button"
                class="m3-icon-btn h-7 w-7"
                :title="t.promoteToManual"
                :disabled="!store.adminStatus.value"
                @click="store.promoteAutoToManual(row.rule.listen_addr, Number(row.rule.listen_port))"
              >
                <span class="i-material-symbols-lock-rounded text-[15px]" />
              </button>

              <button
                v-if="isOutdated(row.rule)"
                type="button"
                class="text-[11px] text-md-on-warning-container font-semibold px-2.5 rounded-full bg-md-warning-container inline-flex gap-1 h-7 cursor-pointer items-center disabled:opacity-40 hover:brightness-97"
                :disabled="!store.adminStatus.value || store.isBusy(`sync:${ruleKey(row.rule)}`)"
                :title="t.syncRule"
                @click="store.syncRulesToWslIp([row.rule])"
              >
                <span
                  class="text-[13px]"
                  :class="store.isBusy(`sync:${ruleKey(row.rule)}`) ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-sync-rounded'"
                />
                <span>{{ t.syncRule }}</span>
              </button>

              <button
                v-if="row.rule.transport === 'netsh'"
                type="button"
                class="m3-icon-btn h-7 w-7 hover:text-md-on-error-container hover:bg-md-error-container"
                :title="t.deleteRule"
                :disabled="!store.adminStatus.value || store.isBusy(`delete:${ruleKey(row.rule)}`)"
                @click="store.deleteRule(row.rule)"
              >
                <span
                  class="text-[16px]"
                  :class="store.isBusy(`delete:${ruleKey(row.rule)}`) ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-delete-outline-rounded'"
                />
              </button>
            </div>
          </div>
        </div>
      </template>
    </div>
  </section>
</template>
