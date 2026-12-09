<script setup lang="ts">
import type { AutoForwardPolicy, CustomPanelId, PortProxyRule, ServiceCategory } from './types'
import { useEventListener } from '@vueuse/core'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import AddRuleDialog from './components/AddRuleDialog.vue'
import AppSidebar from './components/AppSidebar.vue'
import AutoPoliciesView from './components/AutoPoliciesView.vue'
import ConsoleView from './components/ConsoleView.vue'
import DockerView from './components/DockerView.vue'
import RulesView from './components/RulesView.vue'
import ServicesView from './components/ServicesView.vue'
import SettingsView from './components/SettingsView.vue'
import TitleBar from './components/TitleBar.vue'
import ToastContainer from './components/ToastContainer.vue'
import TrayPopoverView from './components/TrayPopoverView.vue'
import UpdateDialog from './components/UpdateDialog.vue'
import WindowsPortsView from './components/WindowsPortsView.vue'
import { useFont } from './composables/useFont'
import { useForwardStore } from './composables/useForwardStore'
import { useTheme } from './composables/useTheme'
import { useUpdater } from './composables/useUpdater'
import { useI18n } from './i18n'

useTheme()
useFont()
const { t } = useI18n()
const store = useForwardStore()
const updater = useUpdater()

const activeCustomPanel = computed<CustomPanelId | null>(() => {
  const nav = store.activeNav.value
  return nav.startsWith('panel:')
    ? nav.slice(6) as CustomPanelId
    : null
})

const customPanelMeta = computed<{ category: 'vite' | ServiceCategory, title: string } | null>(() => {
  const id = activeCustomPanel.value
  if (!id || id === 'docker')
    return null
  const labels: Record<Exclude<CustomPanelId, 'docker'>, string> = {
    vite: t.value.catVite,
    frontend: t.value.catFrontend,
    backend: t.value.catBackend,
    database: t.value.catDatabase,
    ai_tools: t.value.catAiTools,
  }
  return { category: id, title: labels[id] }
})

const isPopover = computed(() =>
  typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('view') === 'popover',
)

const showAddDialog = ref(false)
const dialogInitialMode = ref<'manual' | 'policy'>('manual')
const editingPolicy = ref<AutoForwardPolicy | null>(null)
const editingRule = ref<PortProxyRule | null>(null)

let cleanupStore: (() => void) | null = null
let updateCheckTimer: number | null = null

function openAddRule() {
  editingPolicy.value = null
  editingRule.value = null
  dialogInitialMode.value = 'manual'
  showAddDialog.value = true
}

function openAddPolicy() {
  editingPolicy.value = null
  editingRule.value = null
  dialogInitialMode.value = 'policy'
  showAddDialog.value = true
}

function openEditPolicy(policy: AutoForwardPolicy) {
  editingRule.value = null
  editingPolicy.value = policy
  dialogInitialMode.value = 'policy'
  showAddDialog.value = true
}

function openEditRule(rule: PortProxyRule) {
  editingPolicy.value = null
  editingRule.value = rule
  dialogInitialMode.value = 'manual'
  showAddDialog.value = true
}

function closeAddDialog() {
  showAddDialog.value = false
  editingPolicy.value = null
  editingRule.value = null
}

useEventListener(window, 'keydown', (e: KeyboardEvent) => {
  if (isPopover.value)
    return
  if (e.ctrlKey && e.key.toLowerCase() === 'r') {
    e.preventDefault()
    store.refresh(true)
  }
  else if (e.ctrlKey && e.key.toLowerCase() === 'n' && store.adminStatus.value) {
    e.preventDefault()
    openAddRule()
  }
})

onMounted(async () => {
  if (!isPopover.value) {
    cleanupStore = await store.init()
    await updater.loadVersion()
    updateCheckTimer = window.setTimeout(() => {
      updater.checkForUpdate(true)
    }, 2000)
  }
})

onUnmounted(() => {
  if (updateCheckTimer !== null)
    window.clearTimeout(updateCheckTimer)
  cleanupStore?.()
})
</script>

<template>
  <TrayPopoverView v-if="isPopover" />

  <div v-else class="text-md-on-surface font-sans bg-md-surface-low flex flex-col h-screen w-screen overflow-hidden">
    <TitleBar />

    <div class="flex flex-1 min-h-0 overflow-hidden">
      <AppSidebar @open-add-rule="openAddRule" />

      <main class="pb-3 pr-3 flex-1 min-h-0 min-w-0">
        <div class="border border-md-outline-variant/50 rounded-[24px] bg-md-surface h-full w-full shadow-xs overflow-hidden">
          <RulesView
            v-if="store.activeNav.value === 'rules'"
            @open-add-rule="openAddRule"
            @open-edit-rule="openEditRule"
          />
          <ServicesView
            v-else-if="store.activeNav.value === 'services'"
            @open-add-rule="openAddRule"
            @open-add-policy="openAddPolicy"
          />
          <WindowsPortsView v-else-if="store.activeNav.value === 'win_ports'" />
          <DockerView v-else-if="activeCustomPanel === 'docker'" />
          <ServicesView
            v-else-if="customPanelMeta"
            :locked-category="customPanelMeta.category"
            :panel-title="customPanelMeta.title"
            @open-add-rule="openAddRule"
            @open-add-policy="openAddPolicy"
          />
          <AutoPoliciesView
            v-else-if="store.activeNav.value === 'policies'"
            @open-create-policy="openAddPolicy"
            @open-edit-policy="openEditPolicy"
          />
          <SettingsView v-else-if="store.activeNav.value === 'settings'" />
          <ConsoleView v-else />
        </div>
      </main>
    </div>

    <AddRuleDialog
      :open="showAddDialog"
      :initial-mode="dialogInitialMode"
      :editing-policy="editingPolicy"
      :editing-rule="editingRule"
      @close="closeAddDialog"
    />
    <UpdateDialog />
    <ToastContainer />
  </div>
</template>
