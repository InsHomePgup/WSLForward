<script setup lang="ts">
import { computed, onMounted } from 'vue'
import { useFont } from '../composables/useFont'
import { useForwardStore } from '../composables/useForwardStore'
import { useTheme } from '../composables/useTheme'
import { useUpdater } from '../composables/useUpdater'
import { formatMsg, useI18n } from '../i18n'
import FontPicker from './FontPicker.vue'
import M3Switch from './M3Switch.vue'

const { t, locale, setLocale } = useI18n()
const { mode, setTheme } = useTheme()
const font = useFont()
const store = useForwardStore()
const updater = useUpdater()

onMounted(() => {
  font.loadSystemFonts()
})

const backgroundResidentEnabled = computed(() =>
  store.settings.value.close_behavior === 'minimize_to_tray',
)

function toggleBackgroundResident() {
  const nextResident = !backgroundResidentEnabled.value
  store.updateSettings({
    ...store.settings.value,
    close_behavior: nextResident
      ? 'minimize_to_tray'
      : 'direct_exit',
    minimize_to_tray: nextResident,
    launch_at_login_background: nextResident
      ? store.settings.value.launch_at_login_background
      : false,
  })
}

function toggleLaunchAtLogin() {
  const nextLogin = !store.settings.value.launch_at_login_background
  store.updateSettings({
    ...store.settings.value,
    launch_at_login_background: nextLogin,
    close_behavior: nextLogin
      ? 'minimize_to_tray'
      : store.settings.value.close_behavior,
    minimize_to_tray: nextLogin
      ? true
      : store.settings.value.minimize_to_tray,
  })
}
</script>

<template>
  <section class="p-5 flex flex-col gap-4 h-full overflow-hidden">
    <div class="shrink-0">
      <h1 class="text-[20px] text-md-on-surface tracking-tight font-semibold m-0">
        {{ t.settingsTitle }}
      </h1>
      <p class="text-[12px] text-md-on-surface-variant m-0 mt-0.5">
        {{ t.settingsSubtitle }}
      </p>
    </div>

    <div class="no-scrollbar flex-1 gap-3.5 grid grid-cols-1 min-h-0 content-start items-start overflow-y-auto lg:grid-cols-2">
      <div class="flex flex-col gap-3.5">
        <div class="p-4 m3-card flex flex-col gap-3">
          <div class="flex gap-2 items-center">
            <span class="i-material-symbols-bolt-rounded text-[18px] text-md-primary" />
            <h2 class="text-[13px] text-md-on-surface font-semibold m-0">
              {{ t.backgroundSectionTitle }}
            </h2>
          </div>

          <div class="flex gap-4 items-start justify-between">
            <div class="flex flex-col gap-0.5">
              <span class="text-[12px] text-md-on-surface font-medium">{{ t.backgroundRunLabel }}</span>
              <span class="text-[11px] text-md-on-surface-variant/85 leading-relaxed">{{ t.backgroundRunDesc }}</span>
            </div>
            <M3Switch
              :model-value="backgroundResidentEnabled"
              :disabled="store.isBusy('updateSettings')"
              :aria-label="t.backgroundRunLabel"
              @toggle="toggleBackgroundResident"
            />
          </div>

          <div
            v-if="backgroundResidentEnabled"
            class="p-3 border border-md-outline-variant/40 rounded-xl bg-md-surface-low/60 flex flex-col gap-2.5"
          >
            <div class="flex flex-wrap gap-2 items-center justify-between">
              <span class="text-[12px] text-md-on-surface font-medium">{{ t.trayModeLabel }}</span>
              <div class="p-0.5 border border-md-outline-variant/60 rounded-lg bg-md-surface-lowest flex gap-0.5">
                <button
                  type="button"
                  class="text-[11px] font-medium px-2.5 py-1 rounded-md cursor-pointer transition-colors"
                  :class="store.settings.value.show_tray_icon
                    ? 'bg-md-primary text-md-on-primary shadow-sm'
                    : 'text-md-on-surface-variant hover:text-md-on-surface'"
                  :disabled="store.isBusy('updateSettings')"
                  @click="store.updateSettings({ ...store.settings.value, show_tray_icon: true })"
                >
                  {{ t.trayModeWithTray }}
                </button>
                <button
                  type="button"
                  class="text-[11px] font-medium px-2.5 py-1 rounded-md cursor-pointer transition-colors"
                  :class="!store.settings.value.show_tray_icon
                    ? 'bg-md-primary text-md-on-primary shadow-sm'
                    : 'text-md-on-surface-variant hover:text-md-on-surface'"
                  :disabled="store.isBusy('updateSettings')"
                  @click="store.updateSettings({ ...store.settings.value, show_tray_icon: false })"
                >
                  {{ t.trayModeNoTray }}
                </button>
              </div>
            </div>

            <div class="flex gap-3 items-center justify-between">
              <p class="text-[11px] text-md-on-surface-variant/85 leading-relaxed m-0">
                {{ store.settings.value.show_tray_icon ? t.trayModeWithTrayDesc : t.trayModeNoTrayDesc }}
              </p>
              <button
                type="button"
                class="m3-btn-outlined text-[11px] px-3 h-7"
                @click="store.quitApp()"
              >
                {{ t.quitBackgroundBtn }}
              </button>
            </div>
          </div>

          <div class="pt-2 border-t border-md-outline-variant/40 flex gap-4 items-start justify-between">
            <div class="flex flex-col gap-0.5">
              <span class="text-[12px] text-md-on-surface font-medium">{{ t.launchAtLoginLabel }}</span>
              <span class="text-[11px] text-md-on-surface-variant/85 leading-relaxed">{{ t.launchAtLoginDesc }}</span>
            </div>
            <M3Switch
              :model-value="store.settings.value.launch_at_login_background"
              :disabled="store.isBusy('updateSettings')"
              :aria-label="t.launchAtLoginLabel"
              @toggle="toggleLaunchAtLogin"
            />
          </div>

          <div class="p-3 border border-md-outline-variant/40 rounded-xl bg-md-surface-low/80 flex gap-2.5 items-start">
            <span class="i-material-symbols-memory-rounded text-[17px] text-md-primary mt-0.5 shrink-0" />
            <div class="flex flex-col gap-0.5">
              <span class="text-[11px] text-md-on-surface font-semibold">{{ t.memoryEstimateTitle }}</span>
              <span class="text-[11px] text-md-on-surface-variant leading-relaxed">{{ t.memoryEstimateDesc }}</span>
            </div>
          </div>
        </div>

        <div class="p-4 m3-card flex flex-col gap-3">
          <div class="flex gap-2 items-center">
            <span class="i-material-symbols-tune-rounded text-[18px] text-md-primary" />
            <h2 class="text-[13px] text-md-on-surface font-semibold m-0">
              {{ t.forwardingBehaviorTitle }}
            </h2>
          </div>

          <div class="flex gap-4 items-center justify-between">
            <span class="text-[12px] text-md-on-surface">{{ t.autoCleanupIdleLabel }}</span>
            <M3Switch
              :model-value="store.settings.value.auto_cleanup_idle_rules"
              :disabled="store.isBusy('updateSettings')"
              :aria-label="t.autoCleanupIdleLabel"
              @toggle="store.updateSettings({ ...store.settings.value, auto_cleanup_idle_rules: !store.settings.value.auto_cleanup_idle_rules })"
            />
          </div>

          <div class="pt-2 border-t border-md-outline-variant/40 flex gap-4 items-center justify-between">
            <span class="text-[12px] text-md-on-surface">{{ t.cleanupOnExitLabel }}</span>
            <M3Switch
              :model-value="store.settings.value.cleanup_auto_on_exit"
              :disabled="store.isBusy('updateSettings')"
              :aria-label="t.cleanupOnExitLabel"
              @toggle="store.updateSettings({ ...store.settings.value, cleanup_auto_on_exit: !store.settings.value.cleanup_auto_on_exit })"
            />
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-3.5">
        <div class="p-4 m3-card flex flex-col gap-3">
          <div class="flex gap-2 items-center justify-between">
            <div class="flex gap-2 items-center">
              <span class="i-material-symbols-font-download-outline-rounded text-[18px] text-md-primary" />
              <h2 class="text-[13px] text-md-on-surface font-semibold m-0">
                {{ t.fontsSectionTitle }}
              </h2>
            </div>
            <button
              v-if="font.hasCustomFonts.value"
              type="button"
              class="m3-btn-text text-[11px] h-7"
              @click="font.resetFonts()"
            >
              {{ t.resetFonts }}
            </button>
          </div>

          <div class="flex gap-4 items-center justify-between">
            <span class="text-[12px] text-md-on-surface">{{ t.englishFontLabel }}</span>
            <FontPicker
              :model-value="font.englishFont.value"
              :fonts="font.systemFonts.value"
              :loading="font.loadingFonts.value"
              @update:model-value="font.setEnglishFont"
            />
          </div>

          <div class="pt-2 border-t border-md-outline-variant/40 flex gap-4 items-center justify-between">
            <span class="text-[12px] text-md-on-surface">{{ t.chineseFontLabel }}</span>
            <FontPicker
              :model-value="font.chineseFont.value"
              :fonts="font.systemFonts.value"
              :loading="font.loadingFonts.value"
              prefer-cjk
              @update:model-value="font.setChineseFont"
            />
          </div>

          <div class="p-3 border border-md-outline-variant/40 rounded-xl bg-md-surface-low/80 flex flex-col gap-1">
            <span class="text-[10px] text-md-on-surface-variant tracking-wide font-semibold uppercase">
              {{ t.fontPreviewLabel }}
            </span>
            <span
              class="text-[13px] text-md-on-surface leading-relaxed"
              :style="{ fontFamily: font.fontStack.value }"
            >
              {{ t.fontPreviewSample }}
            </span>
          </div>
        </div>

        <div class="p-4 m3-card flex flex-col gap-3">
          <div class="flex gap-2 items-center">
            <span class="i-material-symbols-palette-outline text-[18px] text-md-primary" />
            <h2 class="text-[13px] text-md-on-surface font-semibold m-0">
              {{ t.appearanceSectionTitle }}
            </h2>
          </div>

          <div class="flex gap-3 items-center justify-between">
            <span class="text-[12px] text-md-on-surface">{{ t.themeLabel }}</span>
            <div class="p-0.5 border border-md-outline-variant/60 rounded-lg bg-md-surface-low flex gap-0.5">
              <button
                v-for="opt in ([
                  ['light', t.themeLight],
                  ['dark', t.themeDark],
                  ['auto', t.themeSystem],
                ] as const)"
                :key="opt[0]"
                type="button"
                class="text-[11px] font-medium px-2.5 py-1 rounded-md cursor-pointer transition-colors"
                :class="mode === opt[0]
                  ? 'bg-md-primary text-md-on-primary shadow-sm'
                  : 'text-md-on-surface-variant hover:text-md-on-surface'"
                @click="setTheme(opt[0])"
              >
                {{ opt[1] }}
              </button>
            </div>
          </div>

          <div class="pt-2 border-t border-md-outline-variant/40 flex gap-3 items-center justify-between">
            <span class="text-[12px] text-md-on-surface">{{ t.languageLabel }}</span>
            <div class="p-0.5 border border-md-outline-variant/60 rounded-lg bg-md-surface-low flex gap-0.5">
              <button
                type="button"
                class="text-[11px] font-medium px-2.5 py-1 rounded-md cursor-pointer transition-colors"
                :class="locale === 'zh-CN'
                  ? 'bg-md-primary text-md-on-primary shadow-sm'
                  : 'text-md-on-surface-variant hover:text-md-on-surface'"
                @click="setLocale('zh-CN')"
              >
                简体中文
              </button>
              <button
                type="button"
                class="text-[11px] font-medium px-2.5 py-1 rounded-md cursor-pointer transition-colors"
                :class="locale === 'en'
                  ? 'bg-md-primary text-md-on-primary shadow-sm'
                  : 'text-md-on-surface-variant hover:text-md-on-surface'"
                @click="setLocale('en')"
              >
                English
              </button>
            </div>
          </div>

          <div class="pt-2 border-t border-md-outline-variant/40 flex gap-3 items-center justify-between">
            <div class="flex flex-col gap-0.5">
              <span class="text-[12px] text-md-on-surface font-medium">{{ t.updatesSectionTitle }}</span>
              <span v-if="updater.currentVersion.value" class="text-[11px] text-md-on-surface-variant font-mono">
                {{ formatMsg(t.currentVersionLabel, { version: updater.currentVersion.value }) }}
              </span>
            </div>
            <button
              type="button"
              class="m3-btn-tonal h-8"
              @click="updater.openUpdateDialog(true)"
            >
              <span class="i-material-symbols-system-update-alt-rounded text-[15px]" />
              <span>{{ updater.availableUpdate.value ? t.updateNow : t.checkUpdate }}</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>
