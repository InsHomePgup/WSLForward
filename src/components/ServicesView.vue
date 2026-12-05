<script setup lang="ts">
import type { DiscoveredService, ServiceVisibility } from '../types'
import { useClipboard } from '@vueuse/core'
import { computed, ref } from 'vue'
import { useForwardStore } from '../composables/useForwardStore'
import { formatMsg, useI18n } from '../i18n'

const emit = defineEmits<{
  (e: 'openAddRule'): void
  (e: 'openAddPolicy'): void
}>()

type ServiceFilter = 'all' | 'lan' | 'local' | 'auto' | 'manual' | 'pinned' | 'conflict'

const { t } = useI18n()
const store = useForwardStore()
const { copy } = useClipboard()

const searchQuery = ref('')
const filterMode = ref<ServiceFilter>('all')
const copiedKey = ref('')
const editingAliasId = ref<string | null>(null)
const aliasDraft = ref('')

const lanExposedCount = computed(() =>
  store.services.value.filter(s => s.visibility === 'lan').length,
)
const autoManagedCount = computed(() =>
  store.services.value.filter(s => s.source === 'auto' && s.visibility !== 'stopped').length,
)
const conflictCount = computed(() =>
  store.services.value.filter(s => s.win_state === 'port_conflict' || s.in_excluded_range || s.avoided_from !== null).length,
)

const filteredServices = computed(() => {
  const q = searchQuery.value.trim().toLowerCase()
  return store.services.value.filter((s) => {
    if (filterMode.value === 'lan' && s.visibility !== 'lan')
      return false
    if (filterMode.value === 'local' && s.visibility !== 'local')
      return false
    if (filterMode.value === 'auto' && s.source !== 'auto')
      return false
    if (filterMode.value === 'manual' && s.source !== 'manual')
      return false
    if (filterMode.value === 'pinned' && !s.pinned)
      return false
    if (filterMode.value === 'conflict' && s.win_state !== 'port_conflict' && !s.in_excluded_range && s.avoided_from === null)
      return false
    if (!q)
      return true
    return (
      s.service_name.toLowerCase().includes(q)
      || (s.alias ?? '').toLowerCase().includes(q)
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

const watcherBadge = computed(() => {
  if (store.watcherStatus.value === 'running')
    return { label: t.value.watcherRunning, cls: 'bg-md-success-container text-md-on-success-container', dot: 'bg-md-success' }
  if (store.watcherStatus.value === 'paused')
    return { label: t.value.watcherPaused, cls: 'bg-md-warning-container text-md-on-warning-container', dot: 'bg-md-warning' }
  return { label: t.value.watcherSleeping, cls: 'bg-md-surface-container text-md-on-surface-variant', dot: 'bg-md-outline' }
})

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

function visOptions(): { value: ServiceVisibility, label: string }[] {
  return [
    { value: 'stopped', label: t.value.visStopped },
    { value: 'local', label: t.value.visLocal },
    { value: 'lan', label: t.value.visLan },
  ]
}
</script>

<template>
  <section class="p-5 flex flex-col gap-4 h-full overflow-hidden">
    <div class="flex shrink-0 flex-wrap gap-3 items-start justify-between">
      <div>
        <div class="flex gap-2.5 items-center">
          <h1 class="text-[20px] text-md-on-surface tracking-tight font-semibold m-0">
            {{ t.servicesTitle }}
          </h1>
          <span
            class="text-[11px] font-semibold px-2.5 py-0.5 rounded-full inline-flex gap-1.5 items-center"
            :class="watcherBadge.cls"
          >
            <span class="rounded-full h-1.5 w-1.5" :class="watcherBadge.dot" />
            <span>{{ watcherBadge.label }}</span>
          </span>
        </div>
        <p class="text-[12px] text-md-on-surface-variant m-0 mt-0.5">
          {{ t.servicesSubtitle }}
        </p>
      </div>

      <div class="flex flex-wrap gap-2 items-center">
        <div class="px-3 py-1.5 rounded-xl bg-md-surface-low flex gap-2 items-center">
          <span class="text-[11px] text-md-on-surface-variant">{{ t.kpiServices }}</span>
          <span class="text-[13px] text-md-on-surface font-semibold tabular-nums">{{ store.services.value.length }}</span>
        </div>
        <div class="px-3 py-1.5 rounded-xl bg-md-primary-container/60 flex gap-2 items-center">
          <span class="text-[11px] text-md-on-primary-container">{{ t.kpiLanExposed }}</span>
          <span class="text-[13px] text-md-on-primary-container font-semibold tabular-nums">{{ lanExposedCount }}</span>
        </div>
        <div class="px-3 py-1.5 rounded-xl bg-md-success-container/60 flex gap-2 items-center">
          <span class="text-[11px] text-md-on-success-container">{{ t.kpiAutoManaged }}</span>
          <span class="text-[13px] text-md-on-success-container font-semibold tabular-nums">{{ autoManagedCount }}</span>
        </div>
        <div
          v-if="conflictCount > 0"
          class="px-3 py-1.5 rounded-xl bg-md-warning-container flex gap-2 items-center"
        >
          <span class="text-[11px] text-md-on-warning-container">{{ t.kpiConflicts }}</span>
          <span class="text-[13px] text-md-on-warning-container font-semibold tabular-nums">{{ conflictCount }}</span>
        </div>

        <button
          type="button"
          class="text-[12px] font-semibold px-3.5 rounded-full inline-flex gap-1.5 h-8 cursor-pointer transition-all items-center"
          :class="store.settings.value.emergency_stop
            ? 'bg-md-error text-md-on-primary shadow-sm'
            : 'bg-md-error-container text-md-on-error-container hover:brightness-97'"
          :title="t.emergencyStopHint"
          :disabled="!store.adminStatus.value || store.isBusy('updateSettings')"
          @click="handleEmergencyClick"
        >
          <span class="i-material-symbols-emergency-rounded text-[16px]" />
          <span>{{ store.settings.value.emergency_stop ? t.emergencyStopActive : t.emergencyStop }}</span>
        </button>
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

    <div class="flex shrink-0 flex-wrap gap-2 items-center justify-between">
      <div class="flex flex-wrap gap-1.5 items-center">
        <div class="mr-1 relative">
          <span class="i-material-symbols-search-rounded text-[17px] text-md-on-surface-variant pointer-events-none left-3 top-1/2 absolute -translate-y-1/2" />
          <input
            v-model="searchQuery"
            :placeholder="t.searchServicesPlaceholder"
            class="text-[12px] text-md-on-surface pl-9 pr-8 outline-none border border-transparent rounded-full bg-md-surface-low h-9 w-64 transition-all placeholder:text-md-on-surface-variant/70 focus:border-md-primary focus:bg-md-surface-lowest"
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

        <button
          v-for="tab in ([
            ['all', t.filterAll],
            ['lan', t.filterLan],
            ['local', t.filterLocal],
            ['auto', t.filterAuto],
            ['manual', t.filterManual],
            ['pinned', t.filterPinned],
            ['conflict', t.filterConflict],
          ] as [ServiceFilter, string][])"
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
      </div>

      <button
        type="button"
        class="m3-btn-tonal h-8"
        :disabled="!store.adminStatus.value"
        @click="emit('openAddPolicy')"
      >
        <span class="i-material-symbols-auto-awesome-rounded text-[16px]" />
        <span>{{ t.newPolicy }}</span>
      </button>
    </div>

    <div
      v-if="store.services.value.length === 0"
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
        @click="searchQuery = ''; filterMode = 'all'"
      >
        {{ t.clearFilters }}
      </button>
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
          <span class="text-[11px] text-md-on-surface-variant px-2 py-0.5 rounded-full bg-md-surface-container tabular-nums">
            {{ group.items.length }}
          </span>
        </div>

        <div class="gap-3 grid grid-cols-[repeat(auto-fill,minmax(310px,1fr))]">
          <div
            v-for="svc in group.items"
            :key="svc.id"
            class="p-4 m3-card flex flex-col gap-3 transition-colors justify-between hover:border-md-primary/40"
            :class="!svc.wsl_live ? 'opacity-70' : ''"
          >
            <div class="flex gap-2 items-start justify-between">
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
                  <span
                    class="rounded-full shrink-0 h-2 w-2"
                    :class="!svc.wsl_live
                      ? 'bg-md-outline'
                      : svc.win_state === 'port_conflict' || svc.in_excluded_range
                        ? 'bg-md-warning'
                        : svc.visibility === 'lan'
                          ? 'bg-md-primary'
                          : svc.visibility === 'local'
                            ? 'bg-md-success'
                            : 'bg-md-outline-variant'"
                  />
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

                <div class="mt-1.5 flex flex-wrap gap-1.5 items-center">
                  <span class="text-[12px] text-md-on-primary-container font-mono font-semibold px-2 py-0.5 rounded-md bg-md-primary-container">
                    :{{ svc.listen_port ?? svc.connect_port }}
                  </span>

                  <span
                    v-if="svc.avoided_from !== null"
                    class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container"
                  >
                    {{ formatMsg(t.avoidedFrom, { from: svc.avoided_from, to: svc.listen_port ?? svc.connect_port }) }}
                  </span>

                  <span
                    class="text-[10px] font-mono px-2 py-0.5 rounded-full"
                    :class="svc.wsl_bind === 'loopback'
                      ? 'bg-md-tertiary-container text-md-on-tertiary-container'
                      : 'bg-md-surface-container text-md-on-surface-variant'"
                  >
                    {{ svc.wsl_bind === 'loopback' ? t.bindLoopback : t.bindAny }}
                  </span>

                  <span
                    v-if="svc.source === 'auto' && svc.visibility !== 'stopped'"
                    class="text-[10px] text-md-on-secondary-container font-semibold px-2 py-0.5 rounded-full bg-md-secondary-container"
                  >
                    Auto{{ svc.policy_name ? ` · ${svc.policy_name}` : '' }}
                  </span>

                  <span
                    v-if="svc.pending_remove_in_secs !== null"
                    class="text-[10px] text-md-on-warning-container font-semibold px-2 py-0.5 rounded-full bg-md-warning-container"
                  >
                    {{ formatMsg(t.graceCountdown, { s: svc.pending_remove_in_secs }) }}
                  </span>

                  <span
                    v-if="!svc.wsl_live && svc.pinned"
                    class="text-[10px] text-md-on-surface-variant px-2 py-0.5 rounded-full bg-md-surface-container"
                  >
                    {{ t.offlinePinned }}
                  </span>
                </div>
              </div>

              <button
                type="button"
                class="m3-icon-btn shrink-0 h-8 w-8"
                :class="svc.pinned ? 'text-md-primary bg-md-primary-container/60' : ''"
                :title="svc.pinned ? t.unpinService : t.pinService"
                :disabled="store.isBusy(`pin:${svc.id}`)"
                @click="store.togglePin(svc)"
              >
                <span
                  class="text-[17px]"
                  :class="svc.pinned ? 'i-material-symbols-keep-rounded' : 'i-material-symbols-keep-outline-rounded'"
                />
              </button>
            </div>

            <div
              v-if="svc.win_state === 'port_conflict' || svc.in_excluded_range || (svc.wsl_bind === 'loopback' && svc.wsl_live && !svc.localhost_forwarded)"
              class="text-[11px] text-md-on-warning-container px-2.5 py-1.5 rounded-xl bg-md-warning-container flex gap-1.5 items-center"
            >
              <span class="i-material-symbols-warning-rounded text-[14px] shrink-0" />
              <span v-if="svc.conflict_pid !== null">{{ formatMsg(t.conflictPidLabel, { pid: svc.conflict_pid }) }}</span>
              <span v-else-if="svc.in_excluded_range">{{ t.excludedRangeLabel }}</span>
              <span v-else>{{ t.localhostDisabledHint }}</span>
            </div>

            <div class="pt-1 flex flex-wrap gap-2 items-center justify-between">
              <div class="p-0.5 rounded-full bg-md-surface-low inline-flex">
                <button
                  v-for="opt in visOptions()"
                  :key="opt.value"
                  type="button"
                  class="text-[11px] font-semibold px-2.5 py-1 rounded-full cursor-pointer transition-all disabled:opacity-40"
                  :class="svc.visibility === opt.value
                    ? opt.value === 'lan'
                      ? 'bg-md-primary text-md-on-primary shadow-xs'
                      : opt.value === 'local'
                        ? 'bg-md-secondary-container text-md-on-secondary-container shadow-xs'
                        : 'bg-md-surface-lowest text-md-on-surface shadow-xs'
                    : 'text-md-on-surface-variant hover:text-md-on-surface'"
                  :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
                  @click="store.setServiceVisibility(svc, opt.value)"
                >
                  {{ opt.label }}
                </button>
              </div>

              <div class="flex gap-1 items-center">
                <button
                  v-if="svc.source === 'auto' && svc.listen_port !== null && svc.transport === 'netsh'"
                  type="button"
                  class="m3-btn-text text-[11px] px-2 h-7"
                  :disabled="!store.adminStatus.value"
                  @click="store.promoteAutoToManual(svc.listen_addr, svc.listen_port)"
                >
                  <span class="i-material-symbols-lock-rounded text-[13px]" />
                  <span>{{ t.promoteToManual }}</span>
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
