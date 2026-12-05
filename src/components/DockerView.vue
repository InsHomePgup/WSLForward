<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useForwardStore } from '../composables/useForwardStore'
import { formatMsg, useI18n } from '../i18n'

type DockerSortBy = 'host_port' | 'container_port' | 'status'
type SortDir = 'asc' | 'desc'

const { t } = useI18n()
const store = useForwardStore()

const searchQuery = ref('')
const selectedId = ref<string | null>(null)
const sortBy = ref<DockerSortBy>('host_port')
const sortDir = ref<SortDir>('asc')

function toggleSort(column: DockerSortBy) {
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

function sortIconFor(column: DockerSortBy): string {
  if (sortBy.value !== column)
    return 'i-material-symbols-unfold-more-rounded opacity-45'
  return sortDir.value === 'asc'
    ? 'i-material-symbols-arrow-upward-rounded text-md-primary'
    : 'i-material-symbols-arrow-downward-rounded text-md-primary'
}

const filteredContainers = computed(() => {
  const q = searchQuery.value.trim().toLowerCase()
  if (!q)
    return store.dockerContainers.value
  return store.dockerContainers.value.filter(
    c =>
      c.name.toLowerCase().includes(q)
      || c.id.toLowerCase().includes(q)
      || (c.compose_project ?? '').toLowerCase().includes(q),
  )
})

watch(filteredContainers, (list) => {
  if (list.length === 0) {
    selectedId.value = null
    return
  }
  if (!selectedId.value || !list.some(c => c.id === selectedId.value))
    selectedId.value = list[0].id
}, { immediate: true })

const selectedContainer = computed(() =>
  filteredContainers.value.find(c => c.id === selectedId.value) ?? null,
)

const unforwardedPortCount = computed(() => {
  if (!selectedContainer.value)
    return 0
  return selectedContainer.value.ports.filter(p => !store.forwardedConnectPorts.value.has(p.host_port)).length
})

const sortedPorts = computed(() => {
  if (!selectedContainer.value)
    return []
  const dir = sortDir.value === 'asc'
    ? 1
    : -1
  return [...selectedContainer.value.ports].sort((a, b) => {
    if (sortBy.value === 'container_port') {
      const ca = a.container_port
      const cb = b.container_port
      if (ca === null && cb !== null)
        return 1
      if (ca !== null && cb === null)
        return -1
      if (ca !== null && cb !== null && ca !== cb)
        return (ca - cb) * dir
    }
    else if (sortBy.value === 'status') {
      const fa = store.forwardedConnectPorts.value.has(a.host_port)
        ? 1
        : 0
      const fb = store.forwardedConnectPorts.value.has(b.host_port)
        ? 1
        : 0
      if (fa !== fb)
        return (fa - fb) * dir
    }
    const hostDiff = a.host_port - b.host_port
    if (hostDiff !== 0) {
      return sortBy.value === 'host_port'
        ? hostDiff * dir
        : hostDiff
    }
    return a.proto.localeCompare(b.proto)
  })
})
</script>

<template>
  <section class="p-5 flex flex-col gap-4 h-full overflow-hidden">
    <div class="flex shrink-0 flex-wrap gap-3 items-start justify-between">
      <div>
        <h1 class="text-[20px] text-md-on-surface tracking-tight font-semibold m-0">
          {{ t.dockerTitle }}
        </h1>
        <p class="text-[12px] text-md-on-surface-variant m-0 mt-0.5">
          {{ t.dockerSubtitle }}
        </p>
      </div>

      <div class="relative">
        <span class="i-material-symbols-search-rounded text-[17px] text-md-on-surface-variant pointer-events-none left-3 top-1/2 absolute -translate-y-1/2" />
        <input
          v-model="searchQuery"
          :placeholder="t.searchContainersPlaceholder"
          class="text-[12px] text-md-on-surface pl-9 pr-4 outline-none border border-transparent rounded-full bg-md-surface-low h-9 w-64 transition-all placeholder:text-md-on-surface-variant/70 focus:border-md-primary focus:bg-md-surface-lowest"
        >
      </div>
    </div>

    <div
      v-if="store.dockerContainers.value.length === 0"
      class="p-8 text-center m3-card flex flex-1 flex-col items-center justify-center"
    >
      <div class="text-md-on-tertiary-container mb-3 rounded-2xl bg-md-tertiary-container/70 flex h-14 w-14 items-center justify-center">
        <span class="i-material-symbols-deployed-code-rounded text-3xl" />
      </div>
      <h2 class="text-[15px] text-md-on-surface font-semibold m-0">
        {{ t.noDockerTitle }}
      </h2>
      <p class="text-[12px] text-md-on-surface-variant leading-relaxed m-0 mt-1 max-w-sm">
        {{ t.noDockerDesc }}
      </p>
    </div>

    <div v-else class="flex flex-1 gap-3 min-h-0 overflow-hidden">
      <div class="p-2 m3-card flex shrink-0 flex-col gap-1 w-64 overflow-y-auto">
        <button
          v-for="c in filteredContainers"
          :key="c.id"
          type="button"
          class="px-3 py-2.5 text-left rounded-xl flex gap-2.5 w-full cursor-pointer transition-colors items-center"
          :class="selectedId === c.id
            ? 'bg-md-secondary-container text-md-on-secondary-container'
            : 'hover:bg-md-surface-low text-md-on-surface'"
          @click="selectedId = c.id"
        >
          <span class="i-material-symbols-deployed-code-rounded text-[18px] shrink-0" />
          <div class="flex-1 min-w-0">
            <div class="text-[12px] font-semibold truncate">
              {{ c.name }}
            </div>
            <div class="text-[10px] font-mono opacity-70">
              {{ c.id.slice(0, 12) }}
            </div>
          </div>
          <span class="text-[10px] font-semibold px-2 py-0.5 rounded-full bg-md-surface-lowest/70 tabular-nums">
            {{ c.ports.length }}
          </span>
        </button>
      </div>

      <div v-if="selectedContainer" class="m3-card flex flex-1 flex-col min-w-0 overflow-hidden">
        <div class="px-4 py-3 border-b border-md-outline-variant/50 flex shrink-0 flex-wrap gap-2 items-center justify-between">
          <div>
            <div class="flex gap-1.5 items-center">
              <span class="text-[15px] text-md-on-surface font-semibold m-0">
                {{ selectedContainer.name }}
              </span>
              <span
                v-if="selectedContainer.compose_project"
                class="text-[10px] text-md-on-tertiary-container font-semibold px-2 py-0.5 rounded-full bg-md-tertiary-container"
              >
                {{ selectedContainer.compose_project }}
              </span>
              <span class="text-[10px] text-md-on-surface-variant font-mono px-2 py-0.5 rounded-full bg-md-surface-container">
                {{ selectedContainer.id.slice(0, 12) }}
              </span>
            </div>
            <p class="text-[11px] text-md-on-surface-variant m-0 mt-0.5">
              {{ formatMsg(t.portsCount, { n: selectedContainer.ports.length }) }}
            </p>
          </div>

          <button
            v-if="selectedContainer.ports.length > 0"
            type="button"
            class="m3-btn-filled px-3.5 h-8"
            :disabled="!store.adminStatus.value || unforwardedPortCount === 0 || store.isBusy(`forwardAll:${selectedContainer.id}`)"
            @click="store.forwardAllPorts(selectedContainer)"
          >
            <span
              class="text-[15px]"
              :class="store.isBusy(`forwardAll:${selectedContainer.id}`) ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-bolt-rounded'"
            />
            <span>{{ t.forwardAll }}</span>
          </button>
        </div>

        <div class="flex-1 overflow-y-auto">
          <table class="text-[12px] text-left w-full border-collapse">
            <thead class="bg-md-surface-low/95 top-0 sticky backdrop-blur-sm">
              <tr class="text-[11px] text-md-on-surface-variant tracking-wide font-semibold border-b border-md-outline-variant/60 uppercase">
                <th class="px-4 py-2.5">
                  <button
                    type="button"
                    class="text-md-on-surface-variant font-semibold inline-flex gap-1 cursor-pointer uppercase items-center hover:text-md-on-surface"
                    @click="toggleSort('host_port')"
                  >
                    <span>{{ t.colHostPort }}</span>
                    <span :class="sortIconFor('host_port')" class="text-[14px]" />
                  </button>
                </th>
                <th class="px-3 py-2.5">
                  <button
                    type="button"
                    class="text-md-on-surface-variant font-semibold inline-flex gap-1 cursor-pointer uppercase items-center hover:text-md-on-surface"
                    @click="toggleSort('container_port')"
                  >
                    <span>{{ t.colContainerPort }}</span>
                    <span :class="sortIconFor('container_port')" class="text-[14px]" />
                  </button>
                </th>
                <th class="px-3 py-2.5">
                  {{ t.colProto }}
                </th>
                <th class="px-3 py-2.5">
                  <button
                    type="button"
                    class="text-md-on-surface-variant font-semibold inline-flex gap-1 cursor-pointer uppercase items-center hover:text-md-on-surface"
                    @click="toggleSort('status')"
                  >
                    <span>{{ t.colPortStatus }}</span>
                    <span :class="sortIconFor('status')" class="text-[14px]" />
                  </button>
                </th>
                <th class="px-4 py-2.5 text-right">
                  {{ t.colActions }}
                </th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="p in sortedPorts"
                :key="`${p.host_ip}:${p.host_port}:${p.proto}`"
                class="border-b border-md-outline-variant/35 hover:bg-md-surface-low/60"
              >
                <td class="font-mono px-4 py-2.5">
                  <span class="text-md-on-primary-container font-semibold px-2 py-0.5 rounded-md bg-md-primary-container">
                    {{ p.host_port }}
                  </span>
                </td>
                <td class="font-mono px-3 py-2.5">
                  <span
                    v-if="p.container_port !== null"
                    class="text-md-on-surface font-semibold px-2 py-0.5 rounded-md bg-md-surface-container"
                  >
                    {{ p.container_port }}
                  </span>
                  <span v-else class="text-md-on-surface-variant">—</span>
                </td>
                <td class="text-[11px] text-md-on-surface-variant font-medium px-3 py-2.5 uppercase">
                  {{ p.proto }}
                </td>
                <td class="px-3 py-2.5">
                  <span
                    class="text-[10px] font-semibold px-2 py-0.5 rounded-full inline-flex items-center"
                    :class="store.forwardedConnectPorts.value.has(p.host_port)
                      ? 'bg-md-success-container text-md-on-success-container'
                      : 'bg-md-surface-container text-md-on-surface-variant'"
                  >
                    {{ store.forwardedConnectPorts.value.has(p.host_port) ? t.alreadyForwarded : t.unforwardedBadge }}
                  </span>
                </td>
                <td class="px-4 py-2.5 text-right">
                  <button
                    type="button"
                    class="m3-btn-tonal text-[11px] px-3 h-7"
                    :disabled="!store.adminStatus.value || store.forwardedConnectPorts.value.has(p.host_port) || store.isBusy(`forward:${p.host_port}`)"
                    @click="store.forwardPort(p.host_port)"
                  >
                    <span
                      v-if="store.isBusy(`forward:${p.host_port}`)"
                      class="i-material-symbols-progress-activity text-[13px] animate-spin"
                    />
                    <span>{{ store.forwardedConnectPorts.value.has(p.host_port) ? t.alreadyForwarded : t.forward }}</span>
                  </button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>

      <div v-else class="text-[13px] text-md-on-surface-variant m3-card flex flex-1 items-center justify-center">
        {{ t.selectContainer }}
      </div>
    </div>
  </section>
</template>
