<script setup lang="ts">
import type { DiscoveredService, ServiceCategory, ServiceVisibility } from '../types'
import { useClipboard } from '@vueuse/core'
import { computed, ref, watch } from 'vue'
import { isViteService, useForwardStore } from '../composables/useForwardStore'
import { useToast } from '../composables/useToast'
import { getDemoParam, isDemoMode } from '../demo/mockSnapshot'
import { formatMsg, useI18n } from '../i18n'

const props = defineProps<{
  lockedCategory?: 'vite' | ServiceCategory | null
  panelTitle?: string
}>()

const emit = defineEmits<{
  (e: 'openAddRule'): void
  (e: 'openAddPolicy'): void
}>()

type CategoryFilter = 'all' | 'vite' | ServiceCategory
type StatusFilter = 'all' | 'unforwarded' | 'local' | 'lan' | 'pinned' | 'conflict'
type ViewMode = 'card' | 'list'

const { t } = useI18n()
const store = useForwardStore()
const { showToast } = useToast()
const { copy } = useClipboard()

const storedView = isDemoMode() && getDemoParam('view')
  ? getDemoParam('view')
  : localStorage.getItem('wslforward-services-view')
const viewMode = ref<ViewMode>(storedView === 'list'
  ? 'list'
  : 'card')
const searchQuery = ref('')
const categoryFilter = ref<CategoryFilter>('all')
const statusFilter = ref<StatusFilter>('all')
const selectedIds = ref<Set<string>>(new Set())
const copiedKey = ref('')
const editingAliasId = ref<string | null>(null)
const aliasDraft = ref('')
const editingPortId = ref<string | null>(null)
const portDraft = ref('')

function setViewMode(mode: ViewMode) {
  viewMode.value = mode
  localStorage.setItem('wslforward-services-view', mode)
}

function isDockerService(s: DiscoveredService): boolean {
  return Boolean(s.docker_container || s.docker_project) || s.category === 'docker'
}

const scopedServices = computed(() => {
  if (props.lockedCategory === 'vite')
    return store.services.value.filter(isViteService)
  if (props.lockedCategory)
    return store.services.value.filter(s => s.category === props.lockedCategory)
  return store.services.value
})

watch(() => props.lockedCategory, () => {
  selectedIds.value = new Set()
})

const categoryCounts = computed(() => {
  const services = store.services.value
  return {
    all: services.length,
    vite: services.filter(isViteService).length,
    frontend: services.filter(s => s.category === 'frontend').length,
    docker: services.filter(isDockerService).length,
    backend: services.filter(s => s.category === 'backend').length,
    database: services.filter(s => s.category === 'database').length,
    ai_tools: services.filter(s => s.category === 'ai_tools').length,
    other: services.filter(s => s.category === 'other').length,
  }
})

const categoryTabs = computed(() => {
  const c = categoryCounts.value
  const allTabs: [CategoryFilter, string, number][] = [
    ['all', t.value.catAll, c.all],
    ['vite', t.value.catVite, c.vite],
    ['frontend', t.value.catFrontend, c.frontend],
    ['docker', t.value.catDocker, c.docker],
    ['backend', t.value.catBackend, c.backend],
    ['database', t.value.catDatabase, c.database],
    ['ai_tools', t.value.catAiTools, c.ai_tools],
    ['other', t.value.catOther, c.other],
  ]
  return allTabs.filter(([key, , count]) => key === 'all' || count > 0 || categoryFilter.value === key)
})

function categoryBadgeLabel(cat: ServiceCategory): string {
  switch (cat) {
    case 'frontend':
      return t.value.catFrontend
    case 'docker':
      return t.value.catDocker
    case 'backend':
      return t.value.catBackend
    case 'database':
      return t.value.catDatabase
    case 'ai_tools':
      return t.value.catAiTools
    default:
      return t.value.catOther
  }
}

const lanExposedCount = computed(() =>
  scopedServices.value.filter(s => s.visibility === 'lan').length,
)
const localOnlyCount = computed(() =>
  scopedServices.value.filter(s => s.visibility === 'local').length,
)
const unforwardedCount = computed(() =>
  scopedServices.value.filter(s => s.visibility === 'stopped').length,
)
const conflictCount = computed(() =>
  scopedServices.value.filter(s => s.win_state === 'port_conflict' || s.in_excluded_range || s.avoided_from !== null).length,
)

const filteredServices = computed(() => {
  const q = searchQuery.value.trim().toLowerCase()
  return scopedServices.value.filter((s) => {
    if (!props.lockedCategory) {
      if (categoryFilter.value === 'vite' && !isViteService(s))
        return false
      if (categoryFilter.value === 'docker' && !isDockerService(s))
        return false
      if (categoryFilter.value !== 'all' && categoryFilter.value !== 'vite' && categoryFilter.value !== 'docker' && s.category !== categoryFilter.value)
        return false
    }

    if (statusFilter.value === 'unforwarded' && s.visibility !== 'stopped')
      return false
    if (statusFilter.value === 'local' && s.visibility !== 'local')
      return false
    if (statusFilter.value === 'lan' && s.visibility !== 'lan')
      return false
    if (statusFilter.value === 'pinned' && !s.pinned)
      return false
    if (statusFilter.value === 'conflict' && s.win_state !== 'port_conflict' && !s.in_excluded_range && s.avoided_from === null)
      return false

    if (!q)
      return true
    return (
      s.service_name.toLowerCase().includes(q)
      || (s.alias ?? '').toLowerCase().includes(q)
      || (s.framework ?? '').toLowerCase().includes(q)
      || (s.project_dir ?? '').toLowerCase().includes(q)
      || (s.process_name ?? '').toLowerCase().includes(q)
      || (s.docker_container ?? '').toLowerCase().includes(q)
      || (s.docker_project ?? '').toLowerCase().includes(q)
      || s.distro.toLowerCase().includes(q)
      || String(s.connect_port).includes(q)
      || String(s.listen_port ?? '').includes(q)
    )
  })
})

const groupedServices = computed(() => {
  const groups = new Map<string, { label: string, kind: 'docker' | 'wsl' | 'pinned', items: DiscoveredService[] }>()
  for (const svc of filteredServices.value) {
    let key: string
    let label: string
    let kind: 'docker' | 'wsl' | 'pinned'
    if (!svc.wsl_live && svc.pinned) {
      key = '__pinned_offline__'
      label = t.value.groupPinnedOffline
      kind = 'pinned'
    }
    else if (svc.docker_project) {
      key = `docker:${svc.docker_project}`
      label = formatMsg(t.value.groupDockerProject, { name: svc.docker_project })
      kind = 'docker'
    }
    else {
      key = `wsl:${svc.distro}`
      label = formatMsg(t.value.groupWslDistro, { name: svc.distro })
      kind = 'wsl'
    }
    let grp = groups.get(key)
    if (!grp) {
      grp = { label, kind, items: [] }
      groups.set(key, grp)
    }
    grp.items.push(svc)
  }
  return Array.from(groups.entries()).map(([key, g]) => ({ key, ...g }))
})

watch(() => store.services.value, (nextList) => {
  const valid = new Set(nextList.map(s => s.id))
  const cleaned = new Set<string>()
  for (const id of selectedIds.value) {
    if (valid.has(id))
      cleaned.add(id)
  }
  selectedIds.value = cleaned
})

const allFilteredSelected = computed(() =>
  filteredServices.value.length > 0 && filteredServices.value.every(s => selectedIds.value.has(s.id)),
)

const selectedServices = computed(() =>
  store.services.value.filter(s => selectedIds.value.has(s.id)),
)

const filteredUnforwardedServices = computed(() =>
  filteredServices.value.filter(s => s.visibility === 'stopped'),
)

const batchLocalCount = computed(() =>
  selectedServices.value.filter(s => s.visibility !== 'local').length,
)

const batchLanCount = computed(() =>
  selectedServices.value.filter(s => s.visibility !== 'lan').length,
)

const batchStopCount = computed(() =>
  selectedServices.value.filter(s => s.visibility !== 'stopped').length,
)

function selectUnforwarded() {
  const next = new Set(selectedIds.value)
  for (const s of filteredUnforwardedServices.value)
    next.add(s.id)
  selectedIds.value = next
}

function toggleSelectAll() {
  const next = new Set(selectedIds.value)
  if (allFilteredSelected.value) {
    for (const s of filteredServices.value)
      next.delete(s.id)
  }
  else {
    for (const s of filteredServices.value)
      next.add(s.id)
  }
  selectedIds.value = next
}

function toggleSelectService(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id))
    next.delete(id)
  else
    next.add(id)
  selectedIds.value = next
}

async function applyBatchVisibility(visibility: ServiceVisibility) {
  const targets = selectedServices.value
  if (targets.length === 0)
    return
  await store.setServicesVisibilityBatch(targets, visibility)
  selectedIds.value = new Set()
}

const watcherBadge = computed(() => {
  if (store.watcherStatus.value === 'running')
    return { label: t.value.watcherRunning, cls: 'bg-md-success-container/70 text-md-on-success-container', dot: 'bg-md-success' }
  if (store.watcherStatus.value === 'paused')
    return { label: t.value.watcherPaused, cls: 'bg-md-warning-container/80 text-md-on-warning-container', dot: 'bg-md-warning' }
  return { label: t.value.watcherSleeping, cls: 'bg-md-surface-container text-md-on-surface-variant', dot: 'bg-md-outline' }
})

function statusTag(svc: DiscoveredService) {
  if (svc.visibility === 'lan')
    return { label: t.value.statusLanOpen, cls: 'bg-md-primary-container/70 text-md-on-primary-container', dot: 'bg-md-primary' }
  if (svc.visibility === 'local')
    return { label: t.value.statusLocalOnly, cls: 'bg-md-success-container/70 text-md-on-success-container', dot: 'bg-md-success' }
  return { label: t.value.statusUnforwarded, cls: 'bg-md-surface-container text-md-on-surface-variant', dot: 'bg-md-outline' }
}

function handleCopyUrl(svc: DiscoveredService) {
  const url = store.serviceUrl(svc)
  if (!url)
    return
  copy(url)
  copiedKey.value = svc.id
  window.setTimeout(() => {
    if (copiedKey.value === svc.id)
      copiedKey.value = ''
  }, 1500)
}

function startEditAlias(svc: DiscoveredService) {
  if (!svc.pinned_id)
    return
  editingAliasId.value = svc.pinned_id
  aliasDraft.value = svc.alias ?? svc.service_name
}

async function commitAlias(svc: DiscoveredService) {
  if (!svc.pinned_id)
    return
  await store.updatePinnedAlias(svc.pinned_id, aliasDraft.value)
  editingAliasId.value = null
}

function startEditPort(svc: DiscoveredService) {
  editingPortId.value = svc.id
  portDraft.value = String(svc.listen_port ?? svc.connect_port)
}

function cancelEditPort() {
  editingPortId.value = null
}

async function commitPort(svc: DiscoveredService) {
  const port = Number(portDraft.value)
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    showToast(t.value.singlePortError, 'warning')
    return
  }
  const err = await store.updateServiceListenPort(svc, port)
  if (!err)
    editingPortId.value = null
}

function handleEmergencyClick() {
  if (store.settings.value.emergency_stop)
    store.toggleEmergencyStop()
  else
    store.emergencyConfirmOpen.value = true
}

async function confirmEmergencyStop() {
  store.emergencyConfirmOpen.value = false
  if (!store.settings.value.emergency_stop)
    await store.toggleEmergencyStop()
}
</script>

<template>
  <section class="p-5 flex flex-col gap-3.5 h-full overflow-hidden">
    <div class="flex shrink-0 flex-wrap gap-3 items-start justify-between">
      <div>
        <div class="flex gap-2.5 items-center">
          <h1 class="text-[20px] text-md-on-surface tracking-tight font-semibold m-0">
            {{ props.lockedCategory && props.panelTitle ? props.panelTitle : t.servicesTitle }}
          </h1>
          <span
            class="text-[11px] font-medium px-2 py-0.5 border border-md-outline-variant/40 rounded-md inline-flex gap-1.5 cursor-default select-none items-center"
            :class="watcherBadge.cls"
          >
            <span class="rounded-sm h-1.5 w-1.5" :class="watcherBadge.dot" />
            <span>{{ watcherBadge.label }}</span>
          </span>
        </div>
        <p class="text-[12px] text-md-on-surface-variant m-0 mt-0.5">
          {{ props.lockedCategory && props.panelTitle ? formatMsg(t.panelScopedSubtitle, { name: props.panelTitle }) : t.servicesSubtitle }}
        </p>
      </div>

      <div class="flex flex-wrap gap-3 items-center">
        <div class="px-2.5 py-1 border border-md-outline-variant/40 rounded-xl bg-md-surface-low/80 flex gap-3 cursor-default select-none items-center">
          <div class="flex gap-1.5 items-center">
            <span class="text-[11px] text-md-on-surface-variant">{{ t.kpiServices }}</span>
            <span class="text-[12px] text-md-on-surface font-semibold tabular-nums">{{ scopedServices.length }}</span>
          </div>
          <span class="bg-md-outline-variant/50 h-3.5 w-px" />
          <div class="flex gap-1.5 items-center">
            <span class="text-[11px] text-md-on-surface-variant">{{ t.visLocal }}</span>
            <span class="text-[12px] text-md-success font-semibold tabular-nums">{{ localOnlyCount }}</span>
          </div>
          <span class="bg-md-outline-variant/50 h-3.5 w-px" />
          <div class="flex gap-1.5 items-center">
            <span class="text-[11px] text-md-on-surface-variant">{{ t.kpiLanExposed }}</span>
            <span class="text-[12px] text-md-primary font-semibold tabular-nums">{{ lanExposedCount }}</span>
          </div>
          <template v-if="conflictCount > 0">
            <span class="bg-md-outline-variant/50 h-3.5 w-px" />
            <div class="flex gap-1.5 items-center">
              <span class="text-[11px] text-md-warning">{{ t.kpiConflicts }}</span>
              <span class="text-[12px] text-md-warning font-semibold tabular-nums">{{ conflictCount }}</span>
            </div>
          </template>
        </div>

        <div class="flex gap-2 items-center">
          <button
            type="button"
            class="m3-btn-tonal h-8"
            :disabled="!store.adminStatus.value"
            @click="emit('openAddPolicy')"
          >
            <span class="i-material-symbols-auto-awesome-rounded text-[15px]" />
            <span>{{ t.newPolicy }}</span>
          </button>

          <button
            type="button"
            class="text-[12px] font-semibold px-3.5 rounded-full inline-flex gap-1.5 h-8 cursor-pointer shadow-xs transition-all items-center"
            :class="store.settings.value.emergency_stop
              ? 'bg-md-error text-md-on-primary shadow-sm'
              : 'bg-md-error-container text-md-on-error-container border border-md-error/25 hover:brightness-97'"
            :title="t.emergencyStopHint"
            :disabled="!store.adminStatus.value || store.isBusy('updateSettings')"
            @click="handleEmergencyClick"
          >
            <span class="i-material-symbols-emergency-rounded text-[15px]" />
            <span>{{ store.settings.value.emergency_stop ? t.emergencyStopActive : t.emergencyStop }}</span>
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="store.dataErrors.value.length > 0"
      class="text-[12px] text-md-on-error-container px-4 py-2 rounded-2xl bg-md-error-container flex shrink-0 flex-col gap-1"
    >
      <div v-for="err in store.dataErrors.value" :key="err" class="flex gap-2 items-center">
        <span class="i-material-symbols-error-outline-rounded text-[16px] shrink-0" />
        <span>{{ err }}</span>
      </div>
    </div>

    <div class="flex shrink-0 flex-col gap-2">
      <div class="flex flex-wrap gap-2 items-center justify-between">
        <div class="flex flex-wrap gap-2 items-center">
          <div class="relative">
            <span class="i-material-symbols-search-rounded text-[17px] text-md-on-surface-variant pointer-events-none left-3 top-1/2 absolute -translate-y-1/2" />
            <input
              v-model="searchQuery"
              :placeholder="t.searchServicesPlaceholder"
              class="text-[12px] text-md-on-surface pl-9 pr-8 outline-none border border-transparent rounded-full bg-md-surface-low h-8 w-64 transition-all placeholder:text-md-on-surface-variant/70 focus:border-md-primary focus:bg-md-surface-lowest"
            >
            <button
              v-if="searchQuery"
              type="button"
              class="text-md-on-surface-variant cursor-pointer right-2 top-1/2 absolute hover:text-md-on-surface -translate-y-1/2"
              @click="searchQuery = ''"
            >
              <span class="i-material-symbols-close-rounded text-[15px]" />
            </button>
          </div>

          <div
            v-if="!props.lockedCategory"
            class="p-0.5 border border-md-outline-variant/50 rounded-full bg-md-surface-low inline-flex flex-wrap gap-0.5 items-center"
          >
            <button
              v-for="cat in categoryTabs"
              :key="cat[0]"
              type="button"
              class="text-[11px] font-semibold px-2.5 rounded-full inline-flex gap-1.5 h-7 cursor-pointer transition-all items-center"
              :class="categoryFilter === cat[0]
                ? 'bg-md-primary text-md-on-primary shadow-xs'
                : 'text-md-on-surface-variant hover:text-md-on-surface'"
              @click="categoryFilter = cat[0]"
            >
              <span>{{ cat[1] }}</span>
              <span class="text-[10px] opacity-80 tabular-nums">{{ cat[2] }}</span>
            </button>
          </div>
        </div>

        <div class="flex gap-2 items-center">
          <button
            v-if="filteredUnforwardedServices.length > 0"
            type="button"
            class="text-[11px] font-medium px-2.5 border border-md-outline-variant/70 rounded-full inline-flex gap-1 h-8 cursor-pointer transition-colors items-center hover:bg-md-on-surface/5"
            @click="selectUnforwarded"
          >
            <span>{{ t.selectUnforwarded }}</span>
            <span class="text-[10px] opacity-75 tabular-nums">({{ filteredUnforwardedServices.length }})</span>
          </button>

          <button
            v-if="filteredServices.length > 0"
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
        </div>
      </div>

      <div class="flex flex-wrap gap-1.5 items-center justify-between">
        <div class="flex flex-wrap gap-1.5 items-center">
          <button
            v-for="tab in ([
              ['all', t.filterAll, scopedServices.length],
              ['unforwarded', t.filterUnforwarded, unforwardedCount],
              ['local', t.filterLocal, localOnlyCount],
              ['lan', t.filterLan, lanExposedCount],
              ['pinned', t.filterPinned, scopedServices.filter(s => s.pinned).length],
              ['conflict', t.filterConflict, conflictCount],
            ] as [StatusFilter, string, number][])"
            :key="tab[0]"
            type="button"
            class="text-[11px] font-medium px-2.5 rounded-full inline-flex gap-1 h-7 cursor-pointer transition-colors items-center"
            :class="statusFilter === tab[0]
              ? 'bg-md-secondary-container text-md-on-secondary-container'
              : 'border border-md-outline-variant/70 text-md-on-surface-variant hover:bg-md-on-surface/5'"
            @click="statusFilter = tab[0]"
          >
            <span>{{ tab[1] }}</span>
            <span v-if="tab[2] > 0" class="text-[10px] opacity-75 tabular-nums">({{ tab[2] }})</span>
          </button>
        </div>

        <div
          v-if="selectedIds.size > 0"
          class="px-3 py-1 border border-md-primary/30 rounded-full bg-md-primary-container/60 flex flex-wrap gap-1.5 items-center"
        >
          <span class="text-[11px] text-md-on-primary-container font-semibold mr-1">
            {{ formatMsg(t.selectedCount, { n: selectedIds.size }) }}
          </span>
          <button
            type="button"
            class="m3-btn-tonal text-[11px] px-2.5 h-6"
            :disabled="!store.adminStatus.value || store.isBusy('batchVis') || batchLocalCount === 0"
            @click="applyBatchVisibility('local')"
          >
            {{ t.batchToLocal }} ({{ batchLocalCount }})
          </button>
          <button
            type="button"
            class="m3-btn-filled text-[11px] px-2.5 h-6"
            :disabled="!store.adminStatus.value || store.isBusy('batchVis') || batchLanCount === 0"
            @click="applyBatchVisibility('lan')"
          >
            {{ t.batchToLan }} ({{ batchLanCount }})
          </button>
          <button
            type="button"
            class="m3-btn-outlined text-[11px] px-2.5 h-6"
            :disabled="!store.adminStatus.value || store.isBusy('batchVis') || batchStopCount === 0"
            @click="applyBatchVisibility('stopped')"
          >
            {{ t.batchStop }} ({{ batchStopCount }})
          </button>
          <button
            type="button"
            class="m3-btn-text text-[11px] px-2 h-6"
            @click="selectedIds = new Set()"
          >
            {{ t.clearSelection }}
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="scopedServices.length === 0"
      class="p-8 text-center m3-card flex flex-1 flex-col items-center justify-center"
    >
      <div class="text-md-primary mb-3 rounded-2xl bg-md-primary-container/60 flex h-14 w-14 items-center justify-center">
        <span class="i-material-symbols-hub-rounded text-3xl" />
      </div>
      <h2 class="text-[15px] text-md-on-surface font-semibold m-0">
        {{ t.noServicesTitle }}
      </h2>
      <p class="text-[12px] text-md-on-surface-variant leading-relaxed m-0 mt-1 max-w-sm">
        {{ t.noServicesDesc }}
      </p>
      <div class="mt-4 flex gap-2 items-center">
        <button
          type="button"
          class="m3-btn-filled"
          :disabled="!store.adminStatus.value"
          @click="emit('openAddPolicy')"
        >
          <span class="i-material-symbols-auto-awesome-rounded text-[16px]" />
          <span>{{ t.newPolicy }}</span>
        </button>
        <button
          type="button"
          class="m3-btn-outlined"
          :disabled="!store.adminStatus.value"
          @click="emit('openAddRule')"
        >
          <span class="i-material-symbols-add-rounded text-[16px]" />
          <span>{{ t.newRule }}</span>
        </button>
      </div>
    </div>

    <div
      v-else-if="filteredServices.length === 0"
      class="p-8 text-center m3-card flex flex-1 flex-col items-center justify-center"
    >
      <span class="i-material-symbols-filter-list-off-rounded text-3xl text-md-on-surface-variant/60 mb-2" />
      <p class="text-[13px] text-md-on-surface-variant m-0">
        {{ t.noMatchingRules }}
      </p>
      <button
        type="button"
        class="m3-btn-text text-md-primary mt-2"
        @click="searchQuery = ''; categoryFilter = 'all'; statusFilter = 'all'"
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
              <th class="px-3 py-2.5 whitespace-nowrap">
                {{ t.colService }}
              </th>
              <th class="px-3 py-2.5 whitespace-nowrap">
                {{ t.colPort }}
              </th>
              <th class="px-3 py-2.5 whitespace-nowrap">
                {{ t.colCurrentStatus }}
              </th>
              <th class="px-4 py-2.5 text-right whitespace-nowrap">
                {{ t.colQuickActions }}
              </th>
            </tr>
          </thead>

          <tbody>
            <tr
              v-for="svc in filteredServices"
              :key="svc.id"
              class="border-b border-md-outline-variant/35 cursor-pointer transition-colors"
              :class="selectedIds.has(svc.id) ? 'bg-md-primary-container/25' : 'hover:bg-md-surface-low/60'"
              @click="toggleSelectService(svc.id)"
            >
              <td class="px-4 py-2.5" @click.stop>
                <input
                  type="checkbox"
                  :checked="selectedIds.has(svc.id)"
                  class="accent-md-primary rounded h-4 w-4 cursor-pointer"
                  @change="toggleSelectService(svc.id)"
                >
              </td>

              <td class="px-3 py-2.5">
                <div class="flex flex-col gap-0.5">
                  <div class="flex gap-1.5 items-center">
                    <span class="text-[13px] text-md-on-surface font-semibold">{{ svc.service_name }}</span>
                    <span
                      v-if="svc.framework"
                      class="text-[10px] text-md-on-tertiary-container font-medium px-1.5 py-0.2 rounded-md bg-md-tertiary-container/70 cursor-default select-none uppercase"
                    >
                      {{ svc.framework }}
                    </span>
                    <span
                      v-else-if="svc.category !== 'other'"
                      class="text-[10px] text-md-on-secondary-container font-medium px-1.5 py-0.2 rounded-md bg-md-secondary-container/60 cursor-default select-none"
                    >
                      {{ categoryBadgeLabel(svc.category) }}
                    </span>
                    <span
                      v-if="svc.docker_project"
                      class="text-[10px] text-md-on-tertiary-container font-medium px-1.5 py-0.2 rounded-md bg-md-tertiary-container/70 cursor-default select-none"
                    >
                      {{ svc.docker_project }}
                    </span>
                  </div>
                  <span class="text-[10px] text-md-on-surface-variant cursor-default select-none">
                    {{ svc.distro }}{{ svc.process_name ? ` · ${svc.process_name}` : '' }}
                  </span>
                </div>
              </td>

              <td class="px-3 py-2.5">
                <div v-if="editingPortId === svc.id" class="flex gap-1 items-center" @click.stop>
                  <input
                    v-model="portDraft"
                    type="number"
                    min="1"
                    max="65535"
                    class="m3-input font-mono h-7 w-22"
                    :disabled="store.isBusy(`port:${svc.id}`)"
                    @keyup.enter="commitPort(svc)"
                    @keyup.esc="cancelEditPort"
                  >
                  <button
                    type="button"
                    class="m3-icon-btn text-md-success h-7 w-7"
                    :title="t.saveRuleBtn"
                    :disabled="store.isBusy(`port:${svc.id}`)"
                    @click="commitPort(svc)"
                  >
                    <span
                      class="text-[15px]"
                      :class="store.isBusy(`port:${svc.id}`) ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-check-rounded'"
                    />
                  </button>
                  <button
                    type="button"
                    class="m3-icon-btn h-7 w-7"
                    :title="t.cancel"
                    :disabled="store.isBusy(`port:${svc.id}`)"
                    @click="cancelEditPort"
                  >
                    <span class="i-material-symbols-close-rounded text-[15px]" />
                  </button>
                </div>
                <div v-else class="flex flex-wrap gap-1.5 cursor-default select-none items-center">
                  <span class="text-[12px] text-md-on-surface font-mono font-semibold px-2 py-0.5 border border-md-outline-variant/50 rounded-md bg-md-surface-low">
                    :{{ svc.listen_port ?? svc.connect_port }}
                  </span>
                  <span
                    v-if="svc.listen_port !== null && svc.listen_port !== svc.connect_port"
                    class="text-[10px] text-md-on-surface-variant font-mono"
                  >
                    → :{{ svc.connect_port }}
                  </span>
                  <button
                    v-if="store.adminStatus.value && (svc.visibility !== 'stopped' || svc.pinned)"
                    type="button"
                    class="m3-icon-btn h-6 w-6"
                    :title="t.editListenPort"
                    @click.stop="startEditPort(svc)"
                  >
                    <span class="i-material-symbols-edit-rounded text-[13px]" />
                  </button>
                  <span class="text-[10px] text-md-on-surface-variant font-mono px-1.5 py-0.5 rounded-md bg-md-surface-container">
                    {{ svc.wsl_bind === 'loopback' ? t.bindLoopback : t.bindAny }}
                  </span>
                  <button
                    v-if="svc.avoided_from !== null"
                    type="button"
                    class="text-[10px] text-md-on-warning-container font-medium px-1.5 py-0.5 rounded-md bg-md-warning-container/80 cursor-pointer hover:brightness-97"
                    :title="t.editListenPort"
                    @click.stop="store.adminStatus.value && startEditPort(svc)"
                  >
                    {{ formatMsg(t.avoidedFrom, { from: svc.avoided_from, to: svc.listen_port ?? svc.connect_port }) }}
                  </button>
                  <button
                    v-if="svc.avoided_from !== null && svc.avoided_reason === 'excluded_range'"
                    type="button"
                    class="text-[10px] text-md-on-warning-container font-medium px-1.5 py-0.5 rounded-md bg-md-warning-container inline-flex gap-1 cursor-pointer items-center hover:brightness-95"
                    :title="t.inspectExcludedRange"
                    @click.stop="store.inspectWindowsExcludedPort(svc.avoided_from)"
                  >
                    <span>{{ formatMsg(t.avoidedByExcludedLabel, { port: svc.avoided_from }) }}</span>
                    <span class="i-material-symbols-open-in-new-rounded text-[11px]" />
                  </button>
                  <span
                    v-else-if="svc.avoided_from !== null && svc.avoided_reason === 'reserved_by_rule'"
                    class="text-[10px] text-md-on-warning-container font-medium px-1.5 py-0.5 rounded-md bg-md-warning-container/75"
                  >
                    {{ formatMsg(t.avoidedByRuleLabel, { port: svc.avoided_from }) }}
                  </span>
                  <button
                    v-else-if="svc.avoided_from !== null && (svc.avoided_by_process || svc.avoided_by_pid !== null)"
                    type="button"
                    class="text-[10px] text-md-on-warning-container font-medium px-1.5 py-0.5 rounded-md bg-md-warning-container inline-flex gap-1 cursor-pointer items-center hover:brightness-95"
                    :title="t.inspectOccupier"
                    @click.stop="store.inspectWindowsPort(svc.avoided_from)"
                  >
                    <span>
                      {{
                        svc.avoided_by_process && svc.avoided_by_pid !== null
                          ? formatMsg(t.avoidedByProcessPidLabel, { port: svc.avoided_from, name: svc.avoided_by_process, pid: svc.avoided_by_pid })
                          : svc.avoided_by_process
                            ? formatMsg(t.avoidedByProcessLabel, { port: svc.avoided_from, name: svc.avoided_by_process })
                            : formatMsg(t.conflictPidLabel, { pid: svc.avoided_by_pid! })
                      }}
                    </span>
                    <span class="i-material-symbols-open-in-new-rounded text-[11px]" />
                  </button>
                </div>
              </td>

              <td class="px-3 py-2.5">
                <div class="flex flex-wrap gap-1.5 cursor-default select-none items-center">
                  <span
                    class="text-[10px] font-medium px-2 py-0.5 border border-md-outline-variant/30 rounded-md inline-flex gap-1.5 items-center"
                    :class="statusTag(svc).cls"
                  >
                    <span class="rounded-sm h-1.5 w-1.5" :class="statusTag(svc).dot" />
                    <span>{{ statusTag(svc).label }}</span>
                  </span>
                  <span
                    v-if="svc.source === 'auto' && svc.visibility !== 'stopped'"
                    class="text-[10px] text-md-on-secondary-container font-medium px-1.5 py-0.5 rounded-md bg-md-secondary-container/70"
                  >
                    Auto
                  </span>
                  <span
                    v-if="svc.pending_remove_in_secs !== null"
                    class="text-[10px] text-md-on-warning-container font-medium px-1.5 py-0.5 rounded-md bg-md-warning-container"
                  >
                    {{ formatMsg(t.graceCountdown, { s: svc.pending_remove_in_secs }) }}
                  </span>
                  <button
                    v-if="svc.win_state === 'port_conflict'"
                    type="button"
                    class="text-[10px] text-md-on-warning-container font-medium px-1.5 py-0.5 rounded-md bg-md-warning-container inline-flex gap-1 cursor-pointer items-center hover:brightness-95"
                    :title="t.inspectOccupier"
                    @click.stop="store.inspectWindowsPort(svc.listen_port ?? svc.connect_port)"
                  >
                    <span>
                      {{
                        svc.conflict_process && svc.conflict_pid !== null
                          ? `${svc.conflict_process} · PID ${svc.conflict_pid}`
                          : `PID ${svc.conflict_pid}`
                      }}
                    </span>
                    <span class="i-material-symbols-open-in-new-rounded text-[11px]" />
                  </button>
                </div>
              </td>

              <td class="px-4 py-2.5 text-right whitespace-nowrap" @click.stop>
                <div class="inline-flex gap-1.5 items-center justify-end">
                  <template v-if="svc.visibility === 'stopped'">
                    <button
                      type="button"
                      class="m3-btn-tonal text-[11px] px-2.5 h-7"
                      :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                      @click="store.setServiceVisibility(svc, 'local')"
                    >
                      {{ t.quickForwardLocal }}
                    </button>
                    <button
                      type="button"
                      class="m3-btn-filled text-[11px] px-2.5 h-7"
                      :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                      @click="store.setServiceVisibility(svc, 'lan')"
                    >
                      {{ t.quickForwardLan }}
                    </button>
                  </template>
                  <template v-else-if="svc.visibility === 'local'">
                    <button
                      type="button"
                      class="m3-btn-filled text-[11px] px-2.5 h-7"
                      :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                      @click="store.setServiceVisibility(svc, 'lan')"
                    >
                      {{ t.quickForwardLan }}
                    </button>
                    <button
                      type="button"
                      class="m3-btn-outlined text-[11px] px-2.5 h-7"
                      :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                      @click="store.setServiceVisibility(svc, 'stopped')"
                    >
                      {{ t.stopForward }}
                    </button>
                  </template>
                  <template v-else>
                    <button
                      type="button"
                      class="m3-btn-tonal text-[11px] px-2.5 h-7"
                      :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                      @click="store.setServiceVisibility(svc, 'local')"
                    >
                      {{ t.switchToLocal }}
                    </button>
                    <button
                      type="button"
                      class="m3-btn-outlined text-[11px] px-2.5 h-7"
                      :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                      @click="store.setServiceVisibility(svc, 'stopped')"
                    >
                      {{ t.stopForward }}
                    </button>
                  </template>

                  <button
                    type="button"
                    class="m3-icon-btn h-7 w-7"
                    :title="copiedKey === svc.id ? t.copied : t.copyUrl"
                    :disabled="svc.visibility === 'stopped'"
                    @click="handleCopyUrl(svc)"
                  >
                    <span
                      class="text-[15px]"
                      :class="copiedKey === svc.id ? 'i-material-symbols-check-rounded text-md-success' : 'i-material-symbols-content-copy-rounded'"
                    />
                  </button>

                  <button
                    type="button"
                    class="m3-icon-btn h-7 w-7"
                    :title="t.openInBrowser"
                    :disabled="svc.visibility === 'stopped' || !svc.wsl_live"
                    @click="store.openServiceUrl(svc)"
                  >
                    <span class="i-material-symbols-open-in-new-rounded text-[15px]" />
                  </button>

                  <button
                    type="button"
                    class="m3-icon-btn h-7 w-7"
                    :class="svc.pinned ? 'text-md-primary bg-md-primary-container/60' : ''"
                    :title="svc.pinned ? t.unpinService : t.pinService"
                    :disabled="store.isBusy(`pin:${svc.id}`)"
                    @click="store.togglePin(svc)"
                  >
                    <span
                      class="text-[16px]"
                      :class="svc.pinned ? 'i-material-symbols-keep-rounded' : 'i-material-symbols-keep-outline-rounded'"
                    />
                  </button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>

    <div v-else class="pr-1 flex flex-1 flex-col gap-5 overflow-y-auto">
      <div v-for="group in groupedServices" :key="group.key" class="flex flex-col gap-2.5">
        <div class="flex gap-2 items-center">
          <span
            class="text-[16px]"
            :class="group.kind === 'docker'
              ? 'i-material-symbols-deployed-code-rounded text-md-tertiary'
              : group.kind === 'pinned'
                ? 'i-material-symbols-keep-rounded text-md-on-surface-variant'
                : 'i-material-symbols-terminal-rounded text-md-primary'"
          />
          <h2 class="text-[12px] text-md-on-surface-variant tracking-wide font-semibold m-0 uppercase">
            {{ group.label }}
          </h2>
          <span class="text-[11px] text-md-on-surface-variant px-2 py-0.5 rounded-md bg-md-surface-container tabular-nums">
            {{ group.items.length }}
          </span>
        </div>

        <div class="gap-3 grid grid-cols-[repeat(auto-fill,minmax(320px,1fr))]">
          <div
            v-for="svc in group.items"
            :key="svc.id"
            class="p-4 m3-card flex flex-col gap-3 transition-colors justify-between"
            :class="[
              !svc.wsl_live ? 'opacity-70' : '',
              selectedIds.has(svc.id) ? 'border-md-primary bg-md-primary-container/15' : 'hover:border-md-primary/40',
            ]"
          >
            <div class="flex flex-col gap-2.5">
              <div class="flex gap-2 items-start justify-between">
                <div class="flex flex-1 gap-2.5 min-w-0 items-start">
                  <input
                    type="checkbox"
                    :checked="selectedIds.has(svc.id)"
                    class="mt-0.5 accent-md-primary rounded shrink-0 h-4 w-4 cursor-pointer"
                    @change="toggleSelectService(svc.id)"
                  >

                  <div class="flex-1 min-w-0">
                    <div v-if="editingAliasId && svc.pinned_id === editingAliasId" class="flex gap-1.5 items-center">
                      <input
                        v-model="aliasDraft"
                        class="m3-input flex-1 h-7 min-w-0"
                        @keyup.enter="commitAlias(svc)"
                        @keyup.esc="editingAliasId = null"
                      >
                      <button type="button" class="m3-btn-tonal text-[11px] px-2.5 h-7" @click="commitAlias(svc)">
                        {{ t.saveAlias }}
                      </button>
                    </div>

                    <div v-else class="flex gap-1.5 items-center">
                      <span class="text-[14px] text-md-on-surface font-semibold truncate">
                        {{ svc.service_name }}
                      </span>
                      <button
                        v-if="svc.pinned && svc.pinned_id"
                        type="button"
                        class="m3-icon-btn h-6 w-6"
                        :title="t.editAlias"
                        @click="startEditAlias(svc)"
                      >
                        <span class="i-material-symbols-edit-rounded text-[13px]" />
                      </button>
                    </div>
                  </div>
                </div>

                <button
                  type="button"
                  class="m3-icon-btn shrink-0 h-7 w-7"
                  :class="svc.pinned ? 'text-md-primary bg-md-primary-container/60' : ''"
                  :title="svc.pinned ? t.unpinService : t.pinService"
                  :disabled="store.isBusy(`pin:${svc.id}`)"
                  @click="store.togglePin(svc)"
                >
                  <span
                    class="text-[16px]"
                    :class="svc.pinned ? 'i-material-symbols-keep-rounded' : 'i-material-symbols-keep-outline-rounded'"
                  />
                </button>
              </div>

              <div class="flex flex-wrap gap-1.5 cursor-default select-none items-center">
                <span
                  class="text-[10px] font-medium px-2 py-0.5 border border-md-outline-variant/30 rounded-md inline-flex gap-1.5 items-center"
                  :class="statusTag(svc).cls"
                >
                  <span class="rounded-sm h-1.5 w-1.5" :class="statusTag(svc).dot" />
                  <span>{{ statusTag(svc).label }}</span>
                </span>

                <div v-if="editingPortId === svc.id" class="flex gap-1 items-center" @click.stop>
                  <input
                    v-model="portDraft"
                    type="number"
                    min="1"
                    max="65535"
                    class="m3-input font-mono h-6 w-20"
                    :disabled="store.isBusy(`port:${svc.id}`)"
                    @keyup.enter="commitPort(svc)"
                    @keyup.esc="cancelEditPort"
                  >
                  <button
                    type="button"
                    class="m3-icon-btn text-md-success h-6 w-6"
                    :title="t.saveRuleBtn"
                    :disabled="store.isBusy(`port:${svc.id}`)"
                    @click="commitPort(svc)"
                  >
                    <span
                      class="text-[14px]"
                      :class="store.isBusy(`port:${svc.id}`) ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-check-rounded'"
                    />
                  </button>
                  <button
                    type="button"
                    class="m3-icon-btn h-6 w-6"
                    :title="t.cancel"
                    :disabled="store.isBusy(`port:${svc.id}`)"
                    @click="cancelEditPort"
                  >
                    <span class="i-material-symbols-close-rounded text-[14px]" />
                  </button>
                </div>

                <template v-else>
                  <span class="text-[11px] text-md-on-surface font-mono font-semibold px-2 py-0.5 border border-md-outline-variant/50 rounded-md bg-md-surface-low">
                    :{{ svc.listen_port ?? svc.connect_port }}
                  </span>

                  <span
                    v-if="svc.listen_port !== null && svc.listen_port !== svc.connect_port"
                    class="text-[10px] text-md-on-surface-variant font-mono"
                  >
                    → :{{ svc.connect_port }}
                  </span>

                  <button
                    v-if="store.adminStatus.value && (svc.visibility !== 'stopped' || svc.pinned)"
                    type="button"
                    class="m3-icon-btn h-6 w-6"
                    :title="t.editListenPort"
                    @click.stop="startEditPort(svc)"
                  >
                    <span class="i-material-symbols-edit-rounded text-[13px]" />
                  </button>
                </template>

                <span
                  class="text-[10px] font-mono px-1.5 py-0.5 rounded-md"
                  :class="svc.wsl_bind === 'loopback'
                    ? 'bg-md-tertiary-container/70 text-md-on-tertiary-container'
                    : 'bg-md-surface-container text-md-on-surface-variant'"
                >
                  {{ svc.wsl_bind === 'loopback' ? t.bindLoopback : t.bindAny }}
                </span>

                <span
                  v-if="svc.framework || svc.category !== 'other'"
                  class="text-[10px] text-md-on-tertiary-container font-medium px-1.5 py-0.5 rounded-md bg-md-tertiary-container/70"
                >
                  {{ svc.framework ? svc.framework.toUpperCase() : categoryBadgeLabel(svc.category) }}
                </span>

                <span
                  v-if="svc.source === 'auto' && svc.visibility !== 'stopped'"
                  class="text-[10px] text-md-on-secondary-container font-medium px-1.5 py-0.5 rounded-md bg-md-secondary-container/70"
                >
                  Auto{{ svc.policy_name ? ` · ${svc.policy_name}` : '' }}
                </span>

                <button
                  v-if="svc.avoided_from !== null"
                  type="button"
                  class="text-[10px] text-md-on-warning-container font-medium px-1.5 py-0.5 rounded-md bg-md-warning-container/80 cursor-pointer hover:brightness-97"
                  :title="t.editListenPort"
                  @click.stop="store.adminStatus.value && startEditPort(svc)"
                >
                  {{ formatMsg(t.avoidedFrom, { from: svc.avoided_from, to: svc.listen_port ?? svc.connect_port }) }}
                </button>

                <span
                  v-if="svc.pending_remove_in_secs !== null"
                  class="text-[10px] text-md-on-warning-container font-medium px-1.5 py-0.5 rounded-md bg-md-warning-container"
                >
                  {{ formatMsg(t.graceCountdown, { s: svc.pending_remove_in_secs }) }}
                </span>

                <span
                  v-if="!svc.wsl_live && svc.pinned"
                  class="text-[10px] text-md-on-surface-variant px-1.5 py-0.5 rounded-md bg-md-surface-container"
                >
                  {{ t.offlinePinned }}
                </span>
              </div>

              <div
                v-if="svc.win_state === 'port_conflict' || svc.in_excluded_range || svc.avoided_from !== null || (svc.wsl_bind === 'loopback' && svc.wsl_live && !svc.localhost_forwarded)"
                class="text-[11px] text-md-on-warning-container px-2.5 py-1.5 rounded-lg bg-md-warning-container/80 flex gap-1.5 cursor-default select-none items-center justify-between"
              >
                <div class="flex gap-1.5 min-w-0 items-center">
                  <span class="i-material-symbols-warning-rounded text-[14px] shrink-0" />
                  <span v-if="svc.conflict_pid !== null" class="truncate">
                    {{
                      svc.conflict_process
                        ? formatMsg(t.conflictProcessPidLabel, { name: svc.conflict_process, pid: svc.conflict_pid })
                        : formatMsg(t.conflictPidLabel, { pid: svc.conflict_pid })
                    }}
                  </span>
                  <span v-else-if="svc.in_excluded_range">{{ t.excludedRangeLabel }}</span>
                  <span v-else-if="svc.avoided_from !== null && svc.avoided_reason === 'excluded_range'" class="truncate">
                    {{ formatMsg(t.avoidedByExcludedLabel, { port: svc.avoided_from }) }}
                  </span>
                  <span v-else-if="svc.avoided_from !== null && svc.avoided_reason === 'reserved_by_rule'" class="truncate">
                    {{ formatMsg(t.avoidedByRuleLabel, { port: svc.avoided_from }) }}
                  </span>
                  <span v-else-if="svc.avoided_from !== null && (svc.avoided_by_process || svc.avoided_by_pid !== null)" class="truncate">
                    {{
                      svc.avoided_by_process && svc.avoided_by_pid !== null
                        ? formatMsg(t.avoidedByProcessPidLabel, { port: svc.avoided_from, name: svc.avoided_by_process, pid: svc.avoided_by_pid })
                        : svc.avoided_by_process
                          ? formatMsg(t.avoidedByProcessLabel, { port: svc.avoided_from, name: svc.avoided_by_process })
                          : formatMsg(t.conflictPidLabel, { pid: svc.avoided_by_pid! })
                    }}
                  </span>
                  <span v-else>{{ t.localhostDisabledHint }}</span>
                </div>
                <button
                  v-if="svc.conflict_pid !== null || (svc.avoided_from !== null && (svc.avoided_by_pid !== null || svc.avoided_reason === 'excluded_range'))"
                  type="button"
                  class="text-[10px] text-md-on-surface font-semibold px-2 py-0.5 rounded-full bg-md-surface-lowest shrink-0 cursor-pointer hover:brightness-97"
                  @click.stop="svc.conflict_pid !== null ? store.inspectWindowsPort(svc.listen_port ?? svc.connect_port) : svc.avoided_reason === 'excluded_range' ? store.inspectWindowsExcludedPort(svc.avoided_from!) : store.inspectWindowsPort(svc.avoided_from!)"
                >
                  {{ svc.avoided_reason === 'excluded_range' && svc.conflict_pid === null ? t.inspectExcludedRange : t.inspectOccupier }}
                </button>
              </div>
            </div>

            <div class="pt-2.5 border-t border-md-outline-variant/40 flex flex-wrap gap-1.5 items-center justify-between">
              <div class="flex flex-wrap gap-1.5 items-center">
                <template v-if="svc.visibility === 'stopped'">
                  <button
                    type="button"
                    class="m3-btn-tonal text-[11px] px-3 h-7"
                    :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                    @click="store.setServiceVisibility(svc, 'local')"
                  >
                    {{ t.quickForwardLocal }}
                  </button>
                  <button
                    type="button"
                    class="m3-btn-filled text-[11px] px-3 h-7"
                    :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                    @click="store.setServiceVisibility(svc, 'lan')"
                  >
                    {{ t.quickForwardLan }}
                  </button>
                </template>
                <template v-else-if="svc.visibility === 'local'">
                  <button
                    type="button"
                    class="m3-btn-filled text-[11px] px-3 h-7"
                    :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                    @click="store.setServiceVisibility(svc, 'lan')"
                  >
                    {{ t.quickForwardLan }}
                  </button>
                  <button
                    type="button"
                    class="m3-btn-outlined text-[11px] px-3 h-7"
                    :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                    @click="store.setServiceVisibility(svc, 'stopped')"
                  >
                    {{ t.stopForward }}
                  </button>
                </template>
                <template v-else>
                  <button
                    type="button"
                    class="m3-btn-tonal text-[11px] px-3 h-7"
                    :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                    @click="store.setServiceVisibility(svc, 'local')"
                  >
                    {{ t.switchToLocal }}
                  </button>
                  <button
                    type="button"
                    class="m3-btn-outlined text-[11px] px-3 h-7"
                    :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                    @click="store.setServiceVisibility(svc, 'stopped')"
                  >
                    {{ t.stopForward }}
                  </button>
                </template>
              </div>

              <div class="flex gap-1 items-center">
                <button
                  v-if="svc.source === 'auto' && svc.listen_port !== null && svc.transport === 'netsh'"
                  type="button"
                  class="m3-icon-btn h-7 w-7"
                  :title="t.promoteToManual"
                  :disabled="!store.adminStatus.value"
                  @click="store.promoteAutoToManual(svc.listen_addr, svc.listen_port)"
                >
                  <span class="i-material-symbols-lock-rounded text-[15px]" />
                </button>

                <button
                  type="button"
                  class="m3-icon-btn h-7 w-7"
                  :title="copiedKey === svc.id ? t.copied : t.copyUrl"
                  :disabled="svc.visibility === 'stopped'"
                  @click="handleCopyUrl(svc)"
                >
                  <span
                    class="text-[15px]"
                    :class="copiedKey === svc.id ? 'i-material-symbols-check-rounded text-md-success' : 'i-material-symbols-content-copy-rounded'"
                  />
                </button>

                <button
                  type="button"
                  class="m3-icon-btn h-7 w-7"
                  :title="t.openInBrowser"
                  :disabled="svc.visibility === 'stopped' || !svc.wsl_live"
                  @click="store.openServiceUrl(svc)"
                >
                  <span class="i-material-symbols-open-in-new-rounded text-[15px]" />
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <Teleport to="body">
      <div
        v-if="store.emergencyConfirmOpen.value"
        class="p-4 bg-black/45 flex items-center inset-0 justify-center fixed z-50 backdrop-blur-[2px]"
        @click.self="store.emergencyConfirmOpen.value = false"
      >
        <div class="p-5 border border-md-outline-variant/60 rounded-3xl bg-md-surface-lowest flex flex-col gap-4 max-w-sm w-full shadow-2xl">
          <div class="flex gap-2.5 items-center">
            <div class="text-md-on-error-container rounded-2xl bg-md-error-container flex shrink-0 h-10 w-10 items-center justify-center">
              <span class="i-material-symbols-emergency-rounded text-[20px]" />
            </div>
            <h3 class="text-[16px] text-md-on-surface font-semibold m-0">
              {{ t.emergencyConfirmTitle }}
            </h3>
          </div>
          <p class="text-[12px] text-md-on-surface-variant leading-relaxed m-0">
            {{ t.emergencyConfirmDesc }}
          </p>
          <div class="flex gap-2 justify-end">
            <button type="button" class="m3-btn-text" @click="store.emergencyConfirmOpen.value = false">
              {{ t.cancel }}
            </button>
            <button
              type="button"
              class="m3-btn-danger"
              :disabled="store.isBusy('updateSettings')"
              @click="confirmEmergencyStop"
            >
              <span class="i-material-symbols-emergency-rounded text-[15px]" />
              <span>{{ t.emergencyConfirmBtn }}</span>
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </section>
</template>
