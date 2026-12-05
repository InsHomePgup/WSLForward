<script setup lang="ts">
import type { AutoForwardPolicy } from './types'
import { useEventListener } from '@vueuse/core'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import AddRuleDialog from './components/AddRuleDialog.vue'
import AppSidebar from './components/AppSidebar.vue'
import AutoPoliciesView from './components/AutoPoliciesView.vue'
import ConsoleView from './components/ConsoleView.vue'
import DockerView from './components/DockerView.vue'
import RulesView from './components/RulesView.vue'
import ServicesView from './components/ServicesView.vue'
import TitleBar from './components/TitleBar.vue'
import ToastContainer from './components/ToastContainer.vue'
import TrayPopoverView from './components/TrayPopoverView.vue'
import { useForwardStore } from './composables/useForwardStore'
import { useTheme } from './composables/useTheme'
import { useUpdater } from './composables/useUpdater'

useTheme()
const store = useForwardStore()
const updater = useUpdater()

const isPopover = computed(() =>
  typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('view') === 'popover',
)

const showAddDialog = ref(false)
const dialogInitialMode = ref<'manual' | 'policy'>('manual')
const editingPolicy = ref<AutoForwardPolicy | null>(null)

let cleanupStore: (() => void) | null = null
let updateCheckTimer: number | null = null

function openAddRule() {
  editingPolicy.value = null
  dialogInitialMode.value = 'manual'
  showAddDialog.value = true
}

function openAddPolicy() {
  editingPolicy.value = null
  dialogInitialMode.value = 'policy'
  showAddDialog.value = true
}

function openEditPolicy(policy: AutoForwardPolicy) {
  editingPolicy.value = policy
  dialogInitialMode.value = 'policy'
  showAddDialog.value = true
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
          <ServicesView
            v-if="store.activeNav.value === 'services'"
            @open-add-rule="openAddRule"
            @open-add-policy="openAddPolicy"
          />
          <AutoPoliciesView
            v-else-if="store.activeNav.value === 'policies'"
            @open-create-policy="openAddPolicy"
            @open-edit-policy="openEditPolicy"
          />
          <RulesView
            v-else-if="store.activeNav.value === 'rules'"
            @open-add-rule="openAddRule"
          />
          <DockerView v-else-if="store.activeNav.value === 'docker'" />
          <ConsoleView v-else />
        </div>
      </main>
    </div>

    <AddRuleDialog
      :open="showAddDialog"
      :initial-mode="dialogInitialMode"
      :editing-policy="editingPolicy"
      @close="showAddDialog = false"
    />
    <ToastContainer />
  </div>
</template>
