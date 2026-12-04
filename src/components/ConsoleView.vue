<script setup lang="ts">
import type { ConsoleEntry } from '../types'
import { useClipboard } from '@vueuse/core'
import { computed, ref } from 'vue'
import { useForwardStore } from '../composables/useForwardStore'
import { useToast } from '../composables/useToast'
import { useI18n } from '../i18n'

type LevelFilter = 'all' | ConsoleEntry['level']

const { t } = useI18n()
const store = useForwardStore()
const { showToast } = useToast()
const { copy } = useClipboard()

const levelFilter = ref<LevelFilter>('all')
const showDebug = ref(false)

const filteredLogs = computed(() => {
  if (levelFilter.value === 'all')
    return store.consoleLogs.value
  return store.consoleLogs.value.filter(entry => entry.level === levelFilter.value)
})

function copyAllLogs() {
  const text = filteredLogs.value.map(e => `[${e.time}] [${e.level.toUpperCase()}] ${e.msg}`).join('\n')
  copy(text)
  showToast(t.value.logsCopied, 'success')
}
</script>

<template>
  <section class="p-5 flex flex-col gap-4 h-full overflow-hidden">
    <div class="flex shrink-0 flex-wrap gap-3 items-start justify-between">
      <div>
        <h1 class="text-[20px] text-md-on-surface tracking-tight font-semibold m-0">
          {{ t.consoleTitle }}
        </h1>
        <p class="text-[12px] text-md-on-surface-variant m-0 mt-0.5">
          {{ t.consoleSubtitle }}
        </p>
      </div>

      <div class="flex gap-2 items-center">
        <button
          type="button"
          class="m3-btn-outlined px-3 h-8"
          :disabled="filteredLogs.length === 0"
          @click="copyAllLogs"
        >
          <span class="i-material-symbols-content-copy-rounded text-[15px]" />
          <span>{{ t.copyLogs }}</span>
        </button>

        <button
          type="button"
          class="m3-btn-text h-8"
          :disabled="store.consoleLogs.value.length === 0"
          @click="store.clearLogs()"
        >
          <span class="i-material-symbols-delete-sweep-rounded text-[16px]" />
          <span>{{ t.clearConsole }}</span>
        </button>
      </div>
    </div>

    <div class="flex shrink-0 flex-wrap gap-1.5 items-center">
      <button
        v-for="lvl in (['all', 'info', 'warn', 'error'] as const)"
        :key="lvl"
        type="button"
        class="text-[12px] font-medium px-3 rounded-full h-8 cursor-pointer transition-colors"
        :class="levelFilter === lvl
          ? 'bg-md-secondary-container text-md-on-secondary-container'
          : 'border border-md-outline-variant text-md-on-surface-variant hover:bg-md-on-surface/5'"
        @click="levelFilter = lvl"
      >
        {{ lvl === 'all' ? t.filterAll : lvl === 'info' ? t.filterInfo : lvl === 'warn' ? t.filterWarn : t.filterError }}
      </button>
    </div>

    <div class="m3-card flex flex-1 flex-col min-h-0 overflow-hidden">
      <div class="text-[11px] font-mono p-3 flex-1 select-text overflow-y-auto">
        <div
          v-if="filteredLogs.length === 0"
          class="text-[12px] text-md-on-surface-variant font-sans flex h-full items-center justify-center"
        >
          {{ t.noLogs }}
        </div>

        <div
          v-for="(entry, i) in filteredLogs"
          :key="i"
          class="px-2 py-1 rounded-lg flex gap-2.5 items-start hover:bg-md-surface-low/80"
        >
          <span class="text-md-on-surface-variant/70 shrink-0 tabular-nums">{{ entry.time }}</span>
          <span
            class="text-[10px] font-semibold px-1.5 py-0.2 rounded shrink-0 uppercase"
            :class="entry.level === 'error'
              ? 'bg-md-error-container text-md-on-error-container'
              : entry.level === 'warn'
                ? 'bg-md-warning-container text-md-on-warning-container'
                : 'bg-md-surface-container text-md-on-surface-variant'"
          >
            {{ entry.level }}
          </span>
          <span
            class="leading-relaxed whitespace-pre-wrap break-all"
            :class="entry.level === 'error'
              ? 'text-md-error'
              : entry.level === 'warn'
                ? 'text-md-warning'
                : 'text-md-on-surface'"
          >
            {{ entry.msg }}
          </span>
        </div>
      </div>

      <div
        v-if="store.debugLog.value.length > 0"
        class="border-t border-md-outline-variant/60 bg-md-surface-low/60 shrink-0"
      >
        <button
          type="button"
          class="text-[11px] text-md-on-surface-variant font-semibold px-3.5 py-2 flex w-full cursor-pointer items-center justify-between hover:text-md-on-surface"
          @click="showDebug = !showDebug"
        >
          <span class="flex gap-1.5 items-center">
            <span class="i-material-symbols-bug-report-rounded text-[15px]" />
            <span>{{ t.backendDebug }} ({{ store.debugLog.value.length }})</span>
          </span>
          <span
            class="text-[16px] transition-transform"
            :class="showDebug ? 'i-material-symbols-expand-less-rounded' : 'i-material-symbols-expand-more-rounded'"
          />
        </button>

        <div v-if="showDebug" class="px-3.5 pb-3 flex flex-col gap-1.5 max-h-40 select-text overflow-y-auto">
          <pre
            v-for="(line, idx) in store.debugLog.value"
            :key="idx"
            class="text-[11px] text-md-on-surface-variant font-mono m-0 p-2 border border-md-outline-variant/50 rounded-xl bg-md-surface-lowest whitespace-pre-wrap break-all"
          >{{ line }}</pre>
        </div>
      </div>
    </div>
  </section>
</template>
