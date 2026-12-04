import type { ThemeMode } from '../types'
import { useColorMode } from '@vueuse/core'
import { computed } from 'vue'

const mode = useColorMode<ThemeMode>({
  storageKey: 'wslforward-theme',
  emitAuto: true,
  attribute: 'class',
  selector: 'html',
  modes: {
    auto: 'auto',
    light: 'light',
    dark: 'dark',
  },
})

export function useTheme() {
  const isDark = computed(() => {
    if (mode.value === 'dark')
      return true
    if (mode.value === 'light')
      return false
    return mode.system.value === 'dark'
  })

  function setTheme(next: ThemeMode) {
    mode.value = next
  }

  function cycleTheme() {
    const order: ThemeMode[] = ['auto', 'light', 'dark']
    const idx = order.indexOf(mode.value)
    mode.value = order[(idx + 1) % order.length]
  }

  return {
    mode,
    system: mode.system,
    isDark,
    setTheme,
    cycleTheme,
  }
}
