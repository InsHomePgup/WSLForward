<script setup lang="ts">
import type { DiscoveredService, ServiceVisibility } from '../types'
import { useClipboard } from '@vueuse/core'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useForwardStore } from '../composables/useForwardStore'
import { useTheme } from '../composables/useTheme'
import { useI18n } from '../i18n'

useTheme()
const { t } = useI18n()
const store = useForwardStore()
const { copy } = useClipboard()

const copiedId = ref('')
const confirmingEmergency = ref(false)
let cleanupStore: (() => void) | null = null

function handleEmergencyClick() {
  if (store.settings.value.emergency_stop)
    store.toggleEmergencyStop()
  else
    confirmingEmergency.value = true
}

async function confirmEmergency() {
  confirmingEmergency.value = false
  if (!store.settings.value.emergency_stop)
    await store.toggleEmergencyStop()
}

const visibleServices = computed(() =>
  store.services.value.filter(s => s.wsl_live || s.pinned),
)

function copySvc(svc: DiscoveredService) {
  const url = store.serviceUrl(svc)
  if (!url)
    return
  copy(url)
  copiedId.value = svc.id
  window.setTimeout(() => {
    if (copiedId.value === svc.id)
      copiedId.value = ''
  }, 1500)
}

function visOptions(): { value: ServiceVisibility, label: string }[] {
  return [
    { value: 'stopped', label: t.value.visStopped },
    { value: 'local', label: t.value.visLocal },
    { value: 'lan', label: t.value.visLan },
  ]
}

onMounted(async () => {
  cleanupStore = await store.init()
})

onUnmounted(() => {
  cleanupStore?.()
})
</script>

<template>
  <div class="text-md-on-surface font-sans p-3 bg-md-surface-low flex flex-col gap-2.5 h-screen w-screen select-none overflow-hidden">
    <div class="px-1 flex shrink-0 items-center justify-between">
      <div class="flex gap-2 items-center">
        <img src="/icon.svg" alt="" class="h-5 w-5" draggable="false">
        <span class="text-[13px] font-semibold">{{ t.appName }}</span>
        <span class="text-[10px] text-md-on-surface-variant px-2 py-0.5 rounded-full bg-md-surface-container">
          {{ visibleServices.length }}
        </span>
      </div>

      <div class="flex gap-1 items-center">
        <button
          type="button"
          class="text-[11px] font-semibold px-2.5 rounded-full inline-flex gap-1 h-7 cursor-pointer items-center"
          :class="store.settings.value.emergency_stop
            ? 'bg-md-error text-md-on-primary'
            : 'bg-md-error-container text-md-on-error-container'"
          :disabled="!store.adminStatus.value"
          @click="handleEmergencyClick"
        >
          <span class="i-material-symbols-emergency-rounded text-[14px]" />
          <span>{{ store.settings.value.emergency_stop ? t.visStopped : t.emergencyStop }}</span>
        </button>

        <button
          type="button"
          class="m3-icon-btn h-7 w-7"
          :title="t.popoverOpenMain"
          @click="store.showMainWindow()"
        >
          <span class="i-material-symbols-open-in-full-rounded text-[15px]" />
        </button>
      </div>
    </div>

    <div class="flex flex-1 flex-col gap-2 min-h-0 overflow-y-auto">
      <div
        v-if="visibleServices.length === 0"
        class="text-[12px] text-md-on-surface-variant p-6 text-center m3-card flex flex-1 items-center justify-center"
      >
        {{ t.popoverNoServices }}
      </div>

      <div
        v-for="svc in visibleServices"
        :key="svc.id"
        class="p-2.5 m3-card flex flex-col gap-2"
      >
        <div class="flex gap-2 items-center justify-between">
          <div class="flex gap-1.5 min-w-0 items-center">
            <span
              class="rounded-full shrink-0 h-2 w-2"
              :class="!svc.wsl_live
                ? 'bg-md-outline'
                : svc.visibility === 'lan'
                  ? 'bg-md-primary'
                  : svc.visibility === 'local'
                    ? 'bg-md-success'
                    : 'bg-md-outline-variant'"
            />
            <span class="text-[12px] font-semibold truncate">{{ svc.service_name }}</span>
          </div>

          <span class="text-[11px] text-md-on-primary-container font-mono font-semibold px-1.5 py-0.5 rounded bg-md-primary-container shrink-0">
            :{{ svc.listen_port ?? svc.connect_port }}
          </span>
        </div>

        <div class="flex items-center justify-between">
          <div class="p-0.5 rounded-full bg-md-surface-low inline-flex">
            <button
              v-for="opt in visOptions()"
              :key="opt.value"
              type="button"
              class="text-[10px] font-semibold px-2 py-0.5 rounded-full cursor-pointer transition-all disabled:opacity-40"
              :class="svc.visibility === opt.value
                ? opt.value === 'lan'
                  ? 'bg-md-primary text-md-on-primary'
                  : opt.value === 'local'
                    ? 'bg-md-secondary-container text-md-on-secondary-container'
                    : 'bg-md-surface-lowest text-md-on-surface'
                : 'text-md-on-surface-variant'"
              :disabled="!store.adminStatus.value || store.isBusy(`vis:${svc.id}`)"
              @click="store.setServiceVisibility(svc, opt.value)"
            >
              {{ opt.label }}
            </button>
          </div>

          <div class="flex gap-0.5 items-center">
            <button
              type="button"
              class="m3-icon-btn h-6 w-6"
              :disabled="svc.visibility === 'stopped'"
              @click="copySvc(svc)"
            >
              <span
                class="text-[14px]"
                :class="copiedId === svc.id ? 'i-material-symbols-check-rounded text-md-success' : 'i-material-symbols-content-copy-rounded'"
              />
            </button>
            <button
              type="button"
              class="m3-icon-btn h-6 w-6"
              :disabled="svc.visibility === 'stopped' || !svc.wsl_live"
              @click="store.openServiceUrl(svc)"
            >
              <span class="i-material-symbols-open-in-new-rounded text-[14px]" />
            </button>
          </div>
        </div>
      </div>
    </div>

    <div class="pt-1 border-t border-md-outline-variant/50 flex shrink-0 items-center justify-between">
      <button
        type="button"
        class="m3-btn-text text-[11px] px-2 h-7"
        :disabled="!store.adminStatus.value"
        @click="store.toggleAutoPaused()"
      >
        <span
          class="text-[14px]"
          :class="store.settings.value.auto_forward_paused ? 'i-material-symbols-play-arrow-rounded' : 'i-material-symbols-pause-rounded'"
        />
        <span>{{ store.settings.value.auto_forward_paused ? t.resumeAutoForward : t.pauseAutoForward }}</span>
      </button>

      <div class="flex gap-1 items-center">
        <button
          type="button"
          class="m3-btn-text text-[11px] px-2 h-7"
          @click="store.showMainWindow()"
        >
          {{ t.popoverOpenMain }}
        </button>
        <button
          type="button"
          class="m3-btn-text text-[11px] text-md-error px-2 h-7"
          @click="store.quitApp()"
        >
          {{ t.popoverQuit }}
        </button>
      </div>
    </div>

    <div
      v-if="confirmingEmergency"
      class="p-4 bg-black/50 flex items-center inset-0 justify-center absolute z-50 backdrop-blur-[2px]"
      @click.self="confirmingEmergency = false"
    >
      <div class="p-4 border border-md-outline-variant/60 rounded-2xl bg-md-surface-lowest flex flex-col gap-3 w-full shadow-xl">
        <div class="flex gap-2 items-center">
          <span class="i-material-symbols-emergency-rounded text-[18px] text-md-error shrink-0" />
          <span class="text-[13px] text-md-on-surface font-semibold">{{ t.emergencyConfirmTitle }}</span>
        </div>
        <p class="text-[11px] text-md-on-surface-variant leading-relaxed m-0">
          {{ t.emergencyConfirmDesc }}
        </p>
        <div class="flex gap-2 justify-end">
          <button type="button" class="m3-btn-text text-[11px] px-2.5 h-7" @click="confirmingEmergency = false">
            {{ t.cancel }}
          </button>
          <button type="button" class="m3-btn-danger text-[11px] px-3 h-7" @click="confirmEmergency">
            {{ t.emergencyConfirmBtn }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
