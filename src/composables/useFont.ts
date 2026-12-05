import type { SystemFontInfo } from '../types'
import { invoke } from '@tauri-apps/api/core'
import { computed, ref, watchEffect } from 'vue'
import { DEMO_SYSTEM_FONTS, isDemoMode } from '../demo/mockSnapshot'
import { isTauriRuntime } from './useForwardStore'

const KEY_EN = 'wslforward-font-en'
const KEY_ZH = 'wslforward-font-zh'
const DEFAULT_LATIN_STACK = `'Google Sans Flex', 'Google Sans', 'Inter', 'Segoe UI Variable', 'Segoe UI'`
const DEFAULT_TAIL_STACK = 'system-ui, sans-serif'

const englishFont = ref(localStorage.getItem(KEY_EN) ?? '')
const chineseFont = ref(localStorage.getItem(KEY_ZH) ?? '')
const systemFonts = ref<SystemFontInfo[]>([])
const fontsLoaded = ref(false)
const loadingFonts = ref(false)

function quoteFont(name: string): string {
  const escaped = name.trim().replace(/'/g, `\\'`)
  return `'${escaped}'`
}

export function buildFontStack(enFont: string, zhFont: string): string {
  const latinPart = enFont.trim()
    ? quoteFont(enFont)
    : DEFAULT_LATIN_STACK
  if (zhFont.trim())
    return `${latinPart}, ${quoteFont(zhFont)}, ${DEFAULT_TAIL_STACK}`
  return `${latinPart}, ${DEFAULT_TAIL_STACK}`
}

function applyFontsToDocument() {
  if (typeof document === 'undefined')
    return
  document.documentElement.style.setProperty(
    '--app-font-sans',
    buildFontStack(englishFont.value, chineseFont.value),
  )
}

applyFontsToDocument()

watchEffect(() => {
  localStorage.setItem(KEY_EN, englishFont.value)
  localStorage.setItem(KEY_ZH, chineseFont.value)
  applyFontsToDocument()
})

export function useFont() {
  const fontStack = computed(() => buildFontStack(englishFont.value, chineseFont.value))
  const hasCustomFonts = computed(() => Boolean(englishFont.value || chineseFont.value))

  function setEnglishFont(name: string) {
    englishFont.value = name
  }

  function setChineseFont(name: string) {
    chineseFont.value = name
  }

  function resetFonts() {
    englishFont.value = ''
    chineseFont.value = ''
  }

  async function loadSystemFonts(force = false) {
    if (isDemoMode()) {
      systemFonts.value = DEMO_SYSTEM_FONTS
      fontsLoaded.value = true
      return
    }
    if (!isTauriRuntime() || loadingFonts.value)
      return
    if (fontsLoaded.value && !force)
      return
    loadingFonts.value = true
    try {
      const list = await invoke<SystemFontInfo[]>('list_system_fonts')
      systemFonts.value = list
      fontsLoaded.value = true
    }
    catch {
      systemFonts.value = []
    }
    finally {
      loadingFonts.value = false
    }
  }

  return {
    englishFont,
    chineseFont,
    systemFonts,
    loadingFonts,
    fontStack,
    hasCustomFonts,
    setEnglishFont,
    setChineseFont,
    resetFonts,
    loadSystemFonts,
  }
}
