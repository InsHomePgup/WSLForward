<script setup lang="ts">
import { computed, ref } from 'vue'
import { useForwardStore } from '../composables/useForwardStore'
import { useI18n } from '../i18n'

type PortFilter = 'all' | 'unforwarded' | 'forwarded'
type PortSortMode = 'port-asc' | 'port-desc' | 'unforwarded-first'

const { t } = useI18n()
const store = useForwardStore()

const searchQuery = ref('')
const filterMode = ref<PortFilter>('all')
const sortMode = ref<PortSortMode>('port-asc')

function cycleSortMode() {
  const order: PortSortMode[] = ['port-asc', 'port-desc', 'unforwarded-first']
  const idx = order.indexOf(sortMode.value)
  sortMode.value = order[(idx + 1) % order.length]
}

const sortLabel = computed(() => {
  if (sortMode.value === 'port-desc')
    return t.value.sortPortDesc
  if (sortMode.value === 'unforwarded-first')
    return t.value.sortUnforwardedFirst
  return t.value.sortPortAsc
})

function containersForPort(port: number): string[] {
  const names: string[] = []
  for (const c of store.dockerContainers.value) {
    if (c.ports.some(p => p.host_port === port || p.container_port === port))
      names.push(c.name)
  }
  return names
}

const portCards = computed(() => {
  const q = searchQuery.value.trim().toLowerCase()
  const list = store.wslPorts.value
    .map((port) => {
      const forwarded = store.forwardedConnectPorts.value.has(port)
      const containers = containersForPort(port)
      return { port, forwarded, containers }
    })
    .filter((item) => {
      if (filterMode.value === 'unforwarded' && item.forwarded)
        return false
      if (filterMode.value === 'forwarded' && !item.forwarded)
        return false
      if (!q)
        return true
      return String(item.port).includes(q) || item.containers.some(c => c.toLowerCase().includes(q))
    })

  return [...list].sort((a, b) => {
    if (sortMode.value === 'unforwarded-first' && a.forwarded !== b.forwarded) {
      return a.forwarded
        ? 1
        : -1
    }
    if (sortMode.value === 'port-desc')
      return b.port - a.port
    return a.port - b.port
  })
})

function inspectRule(port: number) {
  store.rulesSearchQuery.value = String(port)
  store.activeNav.value = 'rules'
}
</script>

<template>
  <section class="p-5 flex flex-col gap-4 h-full overflow-hidden">
    <div class="flex shrink-0 flex-wrap gap-3 items-start justify-between">
      <div>
        <h1 class="text-[20px] text-md-on-surface tracking-tight font-semibold m-0">
          {{ t.wslPortsTitle }}
        </h1>
        <p class="text-[12px] text-md-on-surface-variant m-0 mt-0.5">
          {{ t.wslPortsSubtitle }}
        </p>
      </div>
    </div>

    <div
      v-if="store.dataErrors.value.length > 0"
      class="text-[12px] text-md-on-error-container px-4 py-2.5 rounded-2xl bg-md-error-container flex shrink-0 flex-col gap-1"
    >
      <div v-for="err in store.dataErrors.value" :key="err" class="flex gap-2 items-center">
        <span class="i-material-symbols-error-outline-rounded text-[16px] shrink-0" />
        <span>{{ err }}</span>
      </div>
    </div>

    <div class="flex shrink-0 flex-wrap gap-2 items-center">
      <div class="relative">
        <span class="i-material-symbols-search-rounded text-[17px] text-md-on-surface-variant pointer-events-none left-3 top-1/2 absolute -translate-y-1/2" />
        <input
          v-model="searchQuery"
          :placeholder="t.searchPortsPlaceholder"
          class="text-[12px] text-md-on-surface pl-9 pr-4 outline-none border border-transparent rounded-full bg-md-surface-low h-9 w-64 transition-all placeholder:text-md-on-surface-variant/70 focus:border-md-primary focus:bg-md-surface-lowest"
        >
      </div>

      <button
        v-for="tab in (['all', 'unforwarded', 'forwarded'] as const)"
        :key="tab"
        type="button"
        class="text-[12px] font-medium px-3 rounded-full h-8 cursor-pointer transition-colors"
        :class="filterMode === tab
          ? 'bg-md-secondary-container text-md-on-secondary-container'
          : 'border border-md-outline-variant text-md-on-surface-variant hover:bg-md-on-surface/5'"
        @click="filterMode = tab"
      >
        {{ tab === 'all' ? t.filterAll : tab === 'unforwarded' ? t.filterUnforwarded : t.filterForwarded }}
      </button>

      <button
        type="button"
        class="text-[12px] text-md-on-surface-variant font-medium ml-auto px-3 border border-md-outline-variant rounded-full inline-flex gap-1.5 h-8 cursor-pointer transition-colors items-center hover:text-md-on-surface hover:bg-md-on-surface/5"
        @click="cycleSortMode"
      >
        <span class="i-material-symbols-swap-vert-rounded text-[15px]" />
        <span>{{ sortLabel }}</span>
      </button>
    </div>

    <div
      v-if="store.wslPorts.value.length === 0"
      class="p-8 text-center m3-card flex flex-1 flex-col items-center justify-center"
    >
      <div class="text-md-on-surface-variant mb-3 rounded-2xl bg-md-surface-container flex h-14 w-14 items-center justify-center">
        <span class="i-material-symbols-dns-rounded text-3xl" />
      </div>
      <h2 class="text-[15px] text-md-on-surface font-semibold m-0">
        {{ t.noWslPortsTitle }}
      </h2>
      <p class="text-[12px] text-md-on-surface-variant leading-relaxed m-0 mt-1 max-w-sm">
        {{ t.noWslPortsDesc }}
      </p>
    </div>

    <div
      v-else-if="portCards.length === 0"
      class="p-8 text-center m3-card flex flex-1 flex-col items-center justify-center"
    >
      <p class="text-[13px] text-md-on-surface-variant m-0">
        {{ t.noMatchingRules }}
      </p>
    </div>

    <div v-else class="pr-1 flex-1 overflow-y-auto">
      <div class="pb-2 gap-3 grid grid-cols-[repeat(auto-fill,minmax(215px,1fr))]">
        <div
          v-for="item in portCards"
          :key="item.port"
          class="p-3.5 m3-card flex flex-col gap-3 transition-colors justify-between hover:border-md-primary/40"
        >
          <div class="flex gap-2 items-start justify-between">
            <div>
              <span class="text-[20px] text-md-on-surface tracking-tight font-bold font-mono">
                :{{ item.port }}
              </span>
              <div class="mt-1 flex flex-wrap gap-1">
                <span
                  v-for="name in item.containers"
                  :key="name"
                  class="text-[10px] text-md-on-tertiary-container font-semibold px-2 py-0.5 rounded-full bg-md-tertiary-container inline-flex gap-1 items-center"
                >
                  <span class="i-material-symbols-deployed-code-rounded text-[11px]" />
                  {{ name }}
                </span>
              </div>
            </div>

            <span
              class="text-[10px] font-semibold px-2 py-0.5 rounded-full shrink-0"
              :class="item.forwarded
                ? 'bg-md-success-container text-md-on-success-container'
                : 'bg-md-surface-container text-md-on-surface-variant'"
            >
              {{ item.forwarded ? t.forwardedBadge : t.unforwardedBadge }}
            </span>
          </div>

          <div class="flex items-center justify-end">
            <button
              v-if="item.forwarded"
              type="button"
              class="m3-btn-text text-md-primary px-3 h-8"
              @click="inspectRule(item.port)"
            >
              <span class="i-material-symbols-open-in-new-rounded text-[15px]" />
              <span>{{ t.viewRule }}</span>
            </button>

            <button
              v-else
              type="button"
              class="m3-btn-tonal px-3 h-8"
              :disabled="!store.adminStatus.value || store.isBusy(`forward:${item.port}`)"
              @click="store.forwardPort(item.port)"
            >
              <span
                class="text-[15px]"
                :class="store.isBusy(`forward:${item.port}`) ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-arrow-forward-rounded'"
              />
              <span>{{ t.forward }}</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>
