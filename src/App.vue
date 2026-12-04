<script setup lang="ts">
import { useEventListener } from '@vueuse/core'
import { onMounted, onUnmounted, ref } from 'vue'
import AddRuleDialog from './components/AddRuleDialog.vue'
import AppSidebar from './components/AppSidebar.vue'
import ConsoleView from './components/ConsoleView.vue'
import DockerView from './components/DockerView.vue'
import RulesView from './components/RulesView.vue'
import TitleBar from './components/TitleBar.vue'
import ToastContainer from './components/ToastContainer.vue'
import WslPortsView from './components/WslPortsView.vue'
import { useForwardStore } from './composables/useForwardStore'
import { useTheme } from './composables/useTheme'

useTheme()
const store = useForwardStore()
const showAddRule = ref(false)

let cleanupStore: (() => void) | null = null

useEventListener(window, 'keydown', (e: KeyboardEvent) => {
  if (e.ctrlKey && e.key.toLowerCase() === 'r') {
    e.preventDefault()
    store.refresh(true)
  }
  else if (e.ctrlKey && e.key.toLowerCase() === 'n' && store.adminStatus.value) {
    e.preventDefault()
    showAddRule.value = true
  }
})

onMounted(async () => {
  cleanupStore = await store.init()
})

onUnmounted(() => {
  cleanupStore?.()
})
</script>

<template>
  <div class="text-md-on-surface font-sans bg-md-surface-low flex flex-col h-screen w-screen overflow-hidden">
    <TitleBar />

    <div class="flex flex-1 min-h-0 overflow-hidden">
      <AppSidebar @open-add-rule="showAddRule = true" />

      <main class="pb-3 pr-3 flex-1 min-h-0 min-w-0">
        <div class="border border-md-outline-variant/50 rounded-[24px] bg-md-surface h-full w-full shadow-xs overflow-hidden">
          <RulesView
            v-if="store.activeNav.value === 'rules'"
            @open-add-rule="showAddRule = true"
          />
          <WslPortsView v-else-if="store.activeNav.value === 'wsl'" />
          <DockerView v-else-if="store.activeNav.value === 'docker'" />
          <ConsoleView v-else />
        </div>
      </main>
    </div>

    <AddRuleDialog :open="showAddRule" @close="showAddRule = false" />
    <ToastContainer />
  </div>
</template>
