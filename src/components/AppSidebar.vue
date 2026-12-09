<script setup lang="ts">
import type { CustomPanelId, NavTab } from '../types'
import { useClipboard } from '@vueuse/core'
import { computed, ref } from 'vue'
import { isViteService, useForwardStore } from '../composables/useForwardStore'
import { useUpdater } from '../composables/useUpdater'
import { formatMsg, useI18n } from '../i18n'

const emit = defineEmits<{
  (e: 'openAddRule'): void
}>()

const { t } = useI18n()
const store = useForwardStore()
const updater = useUpdater()
const { copy, copied } = useClipboard({ copiedDuring: 1800 })
const showPanelPicker = ref(false)

const navItems = computed<{
  id: NavTab
  label: string
  icon: string
  badge?: number
  badgeDanger?: boolean
}[]>(() => [
  {
    id: 'rules',
    label: t.value.navRules,
    icon: 'i-material-symbols-swap-horiz-rounded',
    badge: store.rules.value.length,
  },
  {
    id: 'services',
    label: t.value.navServices,
    icon: 'i-material-symbols-hub-rounded',
    badge: store.services.value.length,
  },
  {
    id: 'win_ports',
    label: t.value.navWinPorts,
    icon: 'i-material-symbols-desktop-windows-rounded',
    badge: store.winConflictPortsCount.value > 0
      ? store.winConflictPortsCount.value
      : store.winOtherPortsCount.value,
    badgeDanger: store.winConflictPortsCount.value > 0,
  },
  {
    id: 'policies',
    label: t.value.navPolicies,
    icon: 'i-material-symbols-auto-awesome-rounded',
    badge: store.policies.value.filter(p => p.enabled).length,
  },
  {
    id: 'console',
    label: t.value.navConsole,
    icon: 'i-material-symbols-terminal-rounded',
    badge: store.errorCount.value > 0
      ? store.errorCount.value
      : undefined,
    badgeDanger: store.errorCount.value > 0,
  },
  {
    id: 'settings',
    label: t.value.navSettings,
    icon: 'i-material-symbols-settings-rounded',
  },
])

const customPanelCatalog = computed<{
  id: CustomPanelId
  navId: NavTab
  label: string
  icon: string
  badge: number
}[]>(() => [
  {
    id: 'vite',
    navId: 'panel:vite',
    label: t.value.catVite,
    icon: 'i-material-symbols-bolt-rounded',
    badge: store.services.value.filter(isViteService).length,
  },
  {
    id: 'docker',
    navId: 'panel:docker',
    label: t.value.navDocker,
    icon: 'i-material-symbols-deployed-code-rounded',
    badge: store.dockerContainers.value.length,
  },
  {
    id: 'frontend',
    navId: 'panel:frontend',
    label: t.value.catFrontend,
    icon: 'i-material-symbols-web-rounded',
    badge: store.services.value.filter(s => s.category === 'frontend').length,
  },
  {
    id: 'backend',
    navId: 'panel:backend',
    label: t.value.catBackend,
    icon: 'i-material-symbols-dns-rounded',
    badge: store.services.value.filter(s => s.category === 'backend').length,
  },
  {
    id: 'database',
    navId: 'panel:database',
    label: t.value.catDatabase,
    icon: 'i-material-symbols-database-rounded',
    badge: store.services.value.filter(s => s.category === 'database').length,
  },
  {
    id: 'ai_tools',
    navId: 'panel:ai_tools',
    label: t.value.catAiTools,
    icon: 'i-material-symbols-psychology-rounded',
    badge: store.services.value.filter(s => s.category === 'ai_tools').length,
  },
])

const enabledPanelItems = computed(() =>
  customPanelCatalog.value.filter(p => store.enabledCustomPanels.value.includes(p.id)),
)

function copyWslIp() {
  if (store.wslIp.value.trim())
    copy(store.wslIp.value.trim())
}
</script>

<template>
  <aside class="px-3 pb-3 pt-1 bg-md-surface-low flex shrink-0 flex-col gap-3 w-60 select-none">
    <button
      type="button"
      :disabled="!store.adminStatus.value"
      class="text-[13px] text-md-on-secondary-container font-medium px-4 rounded-2xl bg-md-secondary-container flex gap-3 h-12 w-full cursor-pointer shadow-sm transition-all items-center disabled:opacity-45 disabled:pointer-events-none hover:shadow-md active:scale-99 hover:brightness-97"
      @click="emit('openAddRule')"
    >
      <span class="i-material-symbols-add-rounded text-xl" />
      <span>{{ t.newRule }}</span>
    </button>

    <nav class="flex flex-col gap-1">
      <button
        v-for="item in navItems"
        :key="item.id"
        type="button"
        class="text-[13px] font-medium px-3.5 rounded-full flex gap-3 h-10 w-full cursor-pointer transition-colors items-center"
        :class="store.activeNav.value === item.id
          ? 'bg-md-secondary-container text-md-on-secondary-container'
          : 'text-md-on-surface-variant hover:bg-md-on-surface/6 hover:text-md-on-surface'"
        @click="store.activeNav.value = item.id"
      >
        <span :class="item.icon" class="text-[19px] shrink-0" />
        <span class="text-left flex-1 truncate">{{ item.label }}</span>
        <span
          v-if="item.badge !== undefined"
          class="text-[11px] font-semibold px-2 py-0.5 rounded-full tabular-nums"
          :class="item.badgeDanger
            ? 'bg-md-error text-md-on-primary'
            : store.activeNav.value === item.id
              ? 'bg-md-primary/14 text-md-on-secondary-container'
              : 'bg-md-surface-high text-md-on-surface-variant'"
        >
          {{ item.badge }}
        </span>
      </button>
    </nav>

    <div class="pt-2 border-t border-md-outline-variant/40 flex flex-col gap-1.5">
      <div class="px-2 flex items-center justify-between">
        <span class="text-[11px] text-md-on-surface-variant tracking-wide font-semibold uppercase">
          {{ t.customPanelsTitle }}
        </span>
        <button
          type="button"
          class="text-[11px] text-md-primary font-medium px-2 py-0.5 rounded-md cursor-pointer transition-colors hover:bg-md-primary/10"
          @click="showPanelPicker = !showPanelPicker"
        >
          {{ t.customizePanels }}
        </button>
      </div>

      <button
        v-for="item in enabledPanelItems"
        :key="item.navId"
        type="button"
        class="text-[13px] font-medium px-3.5 rounded-full flex gap-3 h-9 w-full cursor-pointer transition-colors items-center"
        :class="store.activeNav.value === item.navId
          ? 'bg-md-secondary-container text-md-on-secondary-container'
          : 'text-md-on-surface-variant hover:bg-md-on-surface/6 hover:text-md-on-surface'"
        @click="store.activeNav.value = item.navId"
      >
        <span :class="item.icon" class="text-[18px] shrink-0" />
        <span class="text-left flex-1 truncate">{{ item.label }}</span>
        <span
          class="text-[11px] font-semibold px-2 py-0.5 rounded-full tabular-nums"
          :class="store.activeNav.value === item.navId
            ? 'bg-md-primary/14 text-md-on-secondary-container'
            : 'bg-md-surface-high text-md-on-surface-variant'"
        >
          {{ item.badge }}
        </span>
      </button>

      <button
        v-if="enabledPanelItems.length === 0 && !showPanelPicker"
        type="button"
        class="text-[11px] text-md-on-surface-variant px-3 border border-md-outline-variant/70 rounded-xl border-dashed flex gap-1.5 h-8 w-full cursor-pointer transition-colors items-center justify-center hover:text-md-on-surface hover:bg-md-on-surface/5"
        @click="showPanelPicker = true"
      >
        <span class="i-material-symbols-tune-rounded text-[14px]" />
        <span>{{ t.addCustomPanelsHint }}</span>
      </button>

      <div v-if="showPanelPicker" class="p-2 rounded-xl bg-md-surface flex flex-wrap gap-1.5">
        <button
          v-for="item in customPanelCatalog"
          :key="item.id"
          type="button"
          class="text-[11px] font-medium px-2.5 border rounded-full inline-flex gap-1 h-7 cursor-pointer transition-colors items-center"
          :class="store.enabledCustomPanels.value.includes(item.id)
            ? 'bg-md-secondary-container text-md-on-secondary-container border-md-primary/30'
            : 'border-md-outline-variant/70 text-md-on-surface-variant hover:text-md-on-surface hover:bg-md-on-surface/5'"
          @click="store.toggleCustomPanel(item.id)"
        >
          <span :class="item.icon" class="text-[13px]" />
          <span>{{ item.label }}</span>
        </button>
      </div>
    </div>

    <div class="flex-1" />

    <div class="px-2.5 py-1.5 m3-card flex gap-1.5 items-center">
      <span
        class="rounded-full shrink-0 h-2 w-2"
        :class="store.wslIp.value ? 'bg-md-success' : 'bg-md-warning'"
      />
      <span class="text-[11px] text-md-on-surface-variant font-semibold shrink-0">WSL</span>
      <span
        class="text-[11px] text-md-on-surface font-mono flex-1 truncate"
        :title="store.wslIp.value || t.wslIp"
      >
        {{ store.wslIp.value || '—' }}
      </span>
      <button
        v-if="store.outdatedRules.value.length > 0"
        type="button"
        class="text-md-on-warning-container rounded-full bg-md-warning-container inline-flex shrink-0 h-6 w-6 cursor-pointer transition-all items-center justify-center disabled:opacity-45 hover:brightness-97"
        :disabled="!store.adminStatus.value || store.isBusy('syncAll')"
        :title="formatMsg(t.syncAllRules, { n: store.outdatedRules.value.length })"
        @click="store.syncRulesToWslIp()"
      >
        <span
          class="text-[13px]"
          :class="store.isBusy('syncAll') ? 'i-material-symbols-progress-activity animate-spin' : 'i-material-symbols-sync-rounded'"
        />
      </button>
      <button
        v-if="store.wslIp.value"
        type="button"
        class="m3-icon-btn shrink-0 h-6 w-6"
        :title="copied ? t.copied : t.copyIp"
        @click="copyWslIp"
      >
        <span
          class="text-[13px]"
          :class="copied ? 'i-material-symbols-check-rounded text-md-success' : 'i-material-symbols-content-copy-rounded'"
        />
      </button>
      <button
        type="button"
        class="m3-icon-btn shrink-0 h-6 w-6"
        :title="t.detect"
        :disabled="store.isBusy('detectIp')"
        @click="store.detectIp(true)"
      >
        <span
          class="i-material-symbols-my-location-rounded text-[13px]"
          :class="store.isBusy('detectIp') ? 'animate-spin text-md-primary' : ''"
        />
      </button>
    </div>

    <div
      v-if="updater.availableUpdate.value"
      class="text-md-on-primary-container p-3 rounded-2xl bg-md-primary-container flex flex-col gap-2"
    >
      <div class="text-[12px] font-semibold flex gap-1.5 items-center">
        <span class="i-material-symbols-system-update-alt-rounded text-[16px] shrink-0" />
        <span class="truncate">{{ formatMsg(t.updateAvailable, { version: updater.availableUpdate.value.version }) }}</span>
      </div>
      <div v-if="updater.currentVersion.value" class="text-[11px] font-mono opacity-85">
        v{{ updater.currentVersion.value }} → v{{ updater.availableUpdate.value.version }}
      </div>
      <div v-if="updater.downloading.value" class="rounded-full bg-md-on-primary-container/15 h-1.5 w-full overflow-hidden">
        <div
          class="rounded-full bg-md-primary h-full transition-all duration-150"
          :style="{ width: `${updater.progressPercent.value}%` }"
        />
      </div>
      <button
        type="button"
        class="m3-btn-filled text-[11px] h-8 w-full"
        :disabled="updater.downloading.value"
        @click="updater.openUpdateDialog(false)"
      >
        <span
          v-if="updater.downloading.value"
          class="i-material-symbols-progress-activity text-[14px] animate-spin"
        />
        <span>{{ updater.downloading.value ? formatMsg(t.downloadingUpdate, { pct: updater.progressPercent.value }) : t.updateNow }}</span>
      </button>
    </div>

    <div
      v-if="store.adminStatus.value"
      class="text-[12px] text-md-on-success-container font-medium px-3 py-2.5 rounded-2xl bg-md-success-container flex gap-2 items-center"
    >
      <span class="i-material-symbols-verified-user-rounded text-[17px] shrink-0" />
      <span class="truncate">{{ t.adminBadge }}</span>
    </div>

    <div
      v-else
      class="text-md-on-warning-container p-3 rounded-2xl bg-md-warning-container flex flex-col gap-2"
    >
      <div class="text-[12px] font-semibold flex gap-2 items-center">
        <span class="i-material-symbols-admin-panel-settings-rounded text-[17px] shrink-0" />
        <span>{{ t.notAdminBadge }}</span>
      </div>
      <p class="text-[11px] leading-relaxed m-0 opacity-90">
        {{ t.notAdminHint }}
      </p>
      <button
        type="button"
        :disabled="store.isBusy('restartAsAdmin')"
        class="text-[11px] text-white font-semibold px-3 rounded-full bg-md-warning flex gap-1.5 h-8 w-full cursor-pointer transition-all items-center justify-center disabled:opacity-50 hover:brightness-105"
        @click="store.restartAsAdmin()"
      >
        <span
          v-if="store.isBusy('restartAsAdmin')"
          class="i-material-symbols-progress-activity text-[14px] animate-spin"
        />
        <span
          v-else
          class="i-material-symbols-shield-rounded text-[14px]"
        />
        <span>{{ t.runAsAdmin }}</span>
      </button>
    </div>

    <div
      v-if="updater.currentVersion.value"
      class="text-[10px] text-md-on-surface-variant/75 font-mono text-center"
    >
      {{ formatMsg(t.currentVersionLabel, { version: updater.currentVersion.value }) }}
    </div>
  </aside>
</template>
