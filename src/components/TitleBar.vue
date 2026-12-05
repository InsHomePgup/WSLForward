<script setup lang="ts">
import { getCurrentWindow } from '@tauri-apps/api/window'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { isTauriRuntime, useForwardStore } from '../composables/useForwardStore'
import { useTheme } from '../composables/useTheme'
import { useUpdater } from '../composables/useUpdater'
import { formatMsg, useI18n } from '../i18n'

const { t, locale, setLocale } = useI18n()
const { mode, cycleTheme } = useTheme()
const store = useForwardStore()
const updater = useUpdater()

const isMaximized = ref(false)
let unlistenResize: (() => void) | null = null

const themeIcon = computed(() => {
  if (mode.value === 'light')
    return 'i-material-symbols-light-mode-rounded'
  if (mode.value === 'dark')
    return 'i-material-symbols-dark-mode-rounded'
  return 'i-material-symbols-contrast-rounded'
})

const themeTitle = computed(() => {
  if (mode.value === 'light')
    return t.value.themeLight
  if (mode.value === 'dark')
    return t.value.themeDark
  return t.value.themeSystem
})

async function minimizeWindow() {
  if (!isTauriRuntime())
    return
  await getCurrentWindow().minimize()
}

async function toggleMaximize() {
  if (!isTauriRuntime())
    return
  const win = getCurrentWindow()
  await win.toggleMaximize()
  isMaximized.value = await win.isMaximized()
}

async function closeWindow() {
  if (!isTauriRuntime())
    return
  await getCurrentWindow().close()
}

onMounted(async () => {
  if (!isTauriRuntime())
    return
  const win = getCurrentWindow()
  isMaximized.value = await win.isMaximized()
  unlistenResize = await win.onResized(async () => {
    isMaximized.value = await win.isMaximized()
  })
})

onUnmounted(() => {
  unlistenResize?.()
})
</script>

<template>
  <header class="pl-3.5 pr-0 bg-md-surface-low flex shrink-0 h-10 select-none items-center justify-between">
    <div class="flex gap-2.5 items-center" data-tauri-drag-region>
      <img src="/icon.svg" alt="" class="shrink-0 h-6 w-6 pointer-events-none" draggable="false">
      <span class="text-[13px] text-md-on-surface tracking-tight font-semibold">{{ t.appName }}</span>
    </div>

    <div
      class="flex-1 h-full"
      data-tauri-drag-region
      @dblclick="toggleMaximize"
    />

    <div class="flex gap-1 h-full items-center">
      <span
        v-if="store.lastUpdated.value"
        class="text-[11px] text-md-on-surface-variant mr-1.5 hidden md:inline"
      >
        {{ t.updatedAt }} {{ store.lastUpdated.value }}
      </span>

      <button
        v-if="updater.availableUpdate.value"
        type="button"
        class="text-[11px] text-md-on-primary font-semibold mr-1 px-2.5 rounded-full bg-md-primary inline-flex gap-1 h-7 cursor-pointer transition-all items-center disabled:opacity-60 hover:brightness-105"
        :title="formatMsg(t.updateAvailable, { version: updater.availableUpdate.value.version })"
        :disabled="updater.downloading.value"
        @click="updater.installUpdate()"
      >
        <span
          class="text-[14px]"
          :class="updater.downloading.value ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-system-update-alt-rounded'"
        />
        <span>{{ updater.downloading.value ? formatMsg(t.downloadingUpdate, { pct: updater.progressPercent.value }) : `v${updater.availableUpdate.value.version}` }}</span>
      </button>

      <button
        v-else
        type="button"
        class="m3-icon-btn"
        :title="updater.checking.value ? t.checkingUpdate : t.checkUpdate"
        :disabled="updater.checking.value"
        @click="updater.checkForUpdate(false)"
      >
        <span
          class="text-[18px]"
          :class="updater.checking.value ? 'i-material-symbols-progress-activity animate-spin text-md-primary' : 'i-material-symbols-system-update-alt-rounded'"
        />
      </button>

      <button
        type="button"
        class="m3-icon-btn"
        :title="t.refresh"
        :disabled="store.isBusy('refresh')"
        @click="store.refresh(true)"
      >
        <span
          class="i-material-symbols-refresh-rounded text-[18px]"
          :class="store.isBusy('refresh') ? 'animate-spin text-md-primary' : ''"
        />
      </button>

      <button
        v-if="updater.availableUpdate.value"
        type="button"
        class="text-[11px] text-md-on-primary font-semibold mr-1 px-2.5 rounded-full bg-md-primary inline-flex gap-1 h-7 cursor-pointer transition-all items-center disabled:opacity-60 hover:brightness-105"
        :title="formatMsg(t.updateAvailable, { version: updater.availableUpdate.value.version })"
        :disabled="updater.downloading.value"
        @click="updater.installUpdate()"
      >
        <span
          class="text-[14px]"
          :class="updater.downloading.value ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-system-update-alt-rounded'"
        />
        <span>{{ updater.downloading.value ? formatMsg(t.downloadingUpdate, { pct: updater.progressPercent.value }) : `v${updater.availableUpdate.value.version}` }}</span>
      </button>

      <button
        v-else
        type="button"
        class="m3-icon-btn"
        :title="updater.checking.value ? t.checkingUpdate : t.checkUpdate"
        :disabled="updater.checking.value"
        @click="updater.checkForUpdate(false)"
      >
        <span
          class="text-[18px]"
          :class="updater.checking.value ? 'i-material-symbols-progress-activity animate-spin text-md-primary' : 'i-material-symbols-system-update-alt-rounded'"
        />
      </button>

      <button
        type="button"
        class="m3-icon-btn"
        :title="themeTitle"
        @click="cycleTheme"
      >
        <span :class="themeIcon" class="text-[18px]" />
      </button>

      <button
        type="button"
        class="text-[11px] text-md-on-surface-variant font-medium px-2.5 rounded-full h-7 cursor-pointer transition-colors hover:text-md-on-surface hover:bg-md-on-surface/8"
        @click="setLocale(locale === 'en' ? 'zh-CN' : 'en')"
      >
        {{ locale === 'en' ? '中文' : 'EN' }}
      </button>

      <div class="mx-1 bg-md-outline-variant/60 h-4 w-px" />

      <button
        type="button"
        class="text-md-on-surface-variant flex h-10 w-11 cursor-pointer transition-colors items-center justify-center hover:text-md-on-surface hover:bg-md-on-surface/8"
        :title="t.minimize"
        @click="minimizeWindow"
      >
        <span class="i-material-symbols-remove-rounded text-[16px]" />
      </button>

      <button
        type="button"
        class="text-md-on-surface-variant flex h-10 w-11 cursor-pointer transition-colors items-center justify-center hover:text-md-on-surface hover:bg-md-on-surface/8"
        :title="isMaximized ? t.restore : t.maximize"
        @click="toggleMaximize"
      >
        <span
          class="text-[15px]"
          :class="isMaximized ? 'i-material-symbols-filter-none-rounded' : 'i-material-symbols-crop-square-rounded'"
        />
      </button>

      <button
        type="button"
        class="text-md-on-surface-variant flex h-10 w-11 cursor-pointer transition-colors items-center justify-center hover:text-white hover:bg-[#e81123]"
        :title="t.close"
        @click="closeWindow"
      >
        <span class="i-material-symbols-close-rounded text-[16px]" />
      </button>
    </div>
  </header>
</template>
