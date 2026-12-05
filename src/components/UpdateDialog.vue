<script setup lang="ts">
import { useUpdater } from '../composables/useUpdater'
import { formatMsg, useI18n } from '../i18n'

const { t } = useI18n()
const updater = useUpdater()

function handleClose() {
  if (!updater.downloading.value)
    updater.closeUpdateDialog()
}
</script>

<template>
  <Teleport to="body">
    <div
      v-if="updater.dialogOpen.value"
      class="p-4 bg-black/45 flex items-center inset-0 justify-center fixed z-50 backdrop-blur-[2px]"
      @click.self="handleClose"
    >
      <div class="p-5 border border-md-outline-variant/60 rounded-3xl bg-md-surface-lowest flex flex-col gap-4 max-w-md w-full shadow-xl">
        <div class="flex gap-3 items-center justify-between">
          <div class="flex gap-2.5 items-center">
            <div class="text-md-primary rounded-xl bg-md-primary-container/70 flex shrink-0 h-9 w-9 items-center justify-center">
              <span class="i-material-symbols-system-update-alt-rounded text-[20px]" />
            </div>
            <div>
              <h2 class="text-[15px] text-md-on-surface font-semibold m-0">
                {{ t.updateDialogTitle }}
              </h2>
              <p class="text-[11px] text-md-on-surface-variant font-mono m-0 mt-0.5">
                {{ t.currentVersionShort }}: v{{ updater.currentVersion.value || '—' }}
              </p>
            </div>
          </div>

          <button
            type="button"
            class="m3-icon-btn h-8 w-8"
            :disabled="updater.downloading.value"
            :title="t.close"
            @click="handleClose"
          >
            <span class="i-material-symbols-close-rounded text-[18px]" />
          </button>
        </div>

        <div
          v-if="updater.checking.value"
          class="p-4 rounded-2xl bg-md-surface-low flex gap-3 items-center"
        >
          <span class="i-material-symbols-progress-activity text-[20px] text-md-primary shrink-0 animate-spin" />
          <span class="text-[13px] text-md-on-surface">{{ t.checkingUpdate }}</span>
        </div>

        <div
          v-else-if="updater.availableUpdate.value"
          class="p-4 rounded-2xl bg-md-primary-container/60 flex flex-col gap-2.5"
        >
          <div class="flex gap-2 items-center justify-between">
            <span class="text-[13px] text-md-on-primary-container font-semibold">
              {{ t.newVersionLabel }}: v{{ updater.availableUpdate.value.version }}
            </span>
            <span
              v-if="updater.currentVersion.value"
              class="text-[11px] text-md-on-primary-container/80 font-mono"
            >
              v{{ updater.currentVersion.value }} → v{{ updater.availableUpdate.value.version }}
            </span>
          </div>

          <div
            v-if="updater.availableUpdate.value.body"
            class="text-[12px] text-md-on-primary-container/90 p-2.5 rounded-xl bg-md-surface-lowest/70 max-h-36 whitespace-pre-wrap overflow-y-auto"
          >
            {{ updater.availableUpdate.value.body }}
          </div>

          <div
            v-if="updater.downloading.value"
            class="flex flex-col gap-1.5"
          >
            <div class="flex items-center justify-between">
              <span class="text-[11px] text-md-on-primary-container font-medium">
                {{ formatMsg(t.downloadingUpdate, { pct: updater.progressPercent.value }) }}
              </span>
              <span class="text-[11px] text-md-on-primary-container font-mono tabular-nums">
                {{ updater.progressPercent.value }}%
              </span>
            </div>
            <div class="rounded-full bg-md-on-primary-container/15 h-2 w-full overflow-hidden">
              <div
                class="rounded-full bg-md-primary h-full transition-all duration-150"
                :style="{ width: `${updater.progressPercent.value}%` }"
              />
            </div>
          </div>
        </div>

        <div
          v-else-if="updater.lastError.value"
          class="text-[12px] text-md-on-error-container p-3.5 rounded-2xl bg-md-error-container flex flex-col gap-1"
        >
          <div class="font-semibold flex gap-1.5 items-center">
            <span class="i-material-symbols-error-outline-rounded text-[16px] shrink-0" />
            <span>{{ t.updateFailed }}</span>
          </div>
          <span class="opacity-90 break-all">{{ updater.lastError.value }}</span>
        </div>

        <div
          v-else-if="updater.checkedOnce.value"
          class="text-[13px] text-md-on-success-container p-3.5 rounded-2xl bg-md-success-container flex gap-2.5 items-center"
        >
          <span class="i-material-symbols-check-circle-rounded text-[18px] text-md-success shrink-0" />
          <span>{{ t.upToDate }}</span>
        </div>

        <div
          v-else
          class="text-[12px] text-md-on-surface-variant p-3.5 rounded-2xl bg-md-surface-low"
        >
          {{ t.updateDialogIdle }}
        </div>

        <div class="flex gap-2 items-center justify-end">
          <button
            type="button"
            class="m3-btn-text"
            :disabled="updater.downloading.value"
            @click="handleClose"
          >
            {{ t.close }}
          </button>

          <button
            v-if="updater.availableUpdate.value"
            type="button"
            class="m3-btn-outlined"
            :disabled="updater.checking.value || updater.downloading.value"
            @click="updater.checkForUpdate(true)"
          >
            {{ t.recheckUpdate }}
          </button>

          <button
            v-if="updater.availableUpdate.value"
            type="button"
            class="m3-btn-filled"
            :disabled="updater.downloading.value"
            @click="updater.installUpdate()"
          >
            <span
              v-if="updater.downloading.value"
              class="i-material-symbols-progress-activity text-[15px] animate-spin"
            />
            <span>{{ updater.downloading.value ? formatMsg(t.downloadingUpdate, { pct: updater.progressPercent.value }) : t.updateNow }}</span>
          </button>

          <button
            v-else
            type="button"
            class="m3-btn-filled"
            :disabled="updater.checking.value"
            @click="updater.checkForUpdate(true)"
          >
            <span
              class="text-[15px]"
              :class="updater.checking.value ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-refresh-rounded'"
            />
            <span>{{ updater.checking.value ? t.checkingUpdate : t.recheckUpdate }}</span>
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
