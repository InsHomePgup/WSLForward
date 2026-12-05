<script setup lang="ts">
import type { SystemFontInfo } from '../types'
import { onClickOutside, useEventListener } from '@vueuse/core'
import { computed, nextTick, ref } from 'vue'
import { useI18n } from '../i18n'

const props = defineProps<{
  modelValue: string
  fonts: SystemFontInfo[]
  preferCjk?: boolean
  loading?: boolean
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void
}>()

const { t } = useI18n()

const rootRef = ref<HTMLElement | null>(null)
const searchInputRef = ref<HTMLInputElement | null>(null)
const open = ref(false)
const query = ref('')

const filteredFonts = computed(() => {
  const q = query.value.trim().toLowerCase()
  const base = q
    ? props.fonts.filter(f => f.name.toLowerCase().includes(q))
    : props.fonts
  if (!props.preferCjk) {
    return {
      recommended: [] as SystemFontInfo[],
      others: base,
    }
  }
  const recommended = base.filter(f => f.supports_cjk)
  const others = base.filter(f => !f.supports_cjk)
  return { recommended, others }
})

const totalCount = computed(() =>
  filteredFonts.value.recommended.length + filteredFonts.value.others.length,
)

async function toggleOpen() {
  open.value = !open.value
  if (open.value) {
    query.value = ''
    await nextTick()
    searchInputRef.value?.focus()
  }
}

function selectFont(name: string) {
  emit('update:modelValue', name)
  open.value = false
}

onClickOutside(rootRef, () => {
  open.value = false
})

useEventListener(window, 'keydown', (e: KeyboardEvent) => {
  if (open.value && e.key === 'Escape')
    open.value = false
})
</script>

<template>
  <div ref="rootRef" class="w-48 relative">
    <button
      type="button"
      class="text-[12px] text-md-on-surface px-3 border border-md-outline-variant rounded-xl bg-md-surface-lowest flex gap-2 h-8 w-full cursor-pointer transition-colors items-center justify-between hover:border-md-primary"
      @click="toggleOpen"
    >
      <span
        class="truncate"
        :style="modelValue ? { fontFamily: `'${modelValue}', sans-serif` } : undefined"
      >
        {{ modelValue || t.fontDefaultOption }}
      </span>
      <span
        class="text-[16px] text-md-on-surface-variant shrink-0 transition-transform"
        :class="open ? 'i-material-symbols-expand-less-rounded' : 'i-material-symbols-expand-more-rounded'"
      />
    </button>

    <div
      v-if="open"
      class="mt-1 border border-md-outline-variant/70 rounded-2xl bg-md-surface-lowest flex flex-col w-64 shadow-xl right-0 top-full absolute z-40 overflow-hidden"
    >
      <div class="p-2 border-b border-md-outline-variant/40">
        <div class="relative">
          <span class="i-material-symbols-search-rounded text-[15px] text-md-on-surface-variant pointer-events-none left-2.5 top-1/2 absolute -translate-y-1/2" />
          <input
            ref="searchInputRef"
            v-model="query"
            :placeholder="t.searchFontPlaceholder"
            class="text-[11px] text-md-on-surface pl-8 pr-2 outline-none border border-md-outline-variant/60 rounded-lg bg-md-surface-low h-7 w-full focus:border-md-primary"
          >
        </div>
      </div>

      <div class="p-1 flex flex-col gap-0.5 max-h-60 overflow-y-auto">
        <button
          type="button"
          class="text-[12px] px-2.5 py-1.5 text-left rounded-lg flex gap-2 w-full cursor-pointer transition-colors items-center justify-between"
          :class="!modelValue
            ? 'bg-md-secondary-container text-md-on-secondary-container font-semibold'
            : 'text-md-on-surface hover:bg-md-surface-low'"
          @click="selectFont('')"
        >
          <span>{{ t.fontDefaultOption }}</span>
          <span v-if="!modelValue" class="i-material-symbols-check-rounded text-[14px]" />
        </button>

        <div v-if="loading" class="text-[11px] text-md-on-surface-variant px-2.5 py-3 flex gap-2 items-center">
          <span class="i-material-symbols-progress-activity text-[14px] text-md-primary animate-spin" />
          <span>{{ t.loadingFonts }}</span>
        </div>

        <template v-else>
          <template v-if="filteredFonts.recommended.length > 0">
            <div class="text-[10px] text-md-on-surface-variant tracking-wide font-semibold px-2.5 pb-0.5 pt-1.5 uppercase">
              {{ t.cjkFontsGroup }}
            </div>
            <button
              v-for="font in filteredFonts.recommended"
              :key="`cjk-${font.name}`"
              type="button"
              class="text-[12px] px-2.5 py-1.5 text-left rounded-lg flex gap-2 w-full cursor-pointer transition-colors items-center justify-between"
              :class="modelValue === font.name
                ? 'bg-md-secondary-container text-md-on-secondary-container font-semibold'
                : 'text-md-on-surface hover:bg-md-surface-low'"
              @click="selectFont(font.name)"
            >
              <span class="truncate" :style="{ fontFamily: `'${font.name}', sans-serif` }">
                {{ font.name }}
              </span>
              <span v-if="modelValue === font.name" class="i-material-symbols-check-rounded text-[14px] shrink-0" />
            </button>
          </template>

          <template v-if="filteredFonts.others.length > 0">
            <div
              v-if="preferCjk && filteredFonts.recommended.length > 0"
              class="text-[10px] text-md-on-surface-variant tracking-wide font-semibold px-2.5 pb-0.5 pt-2 uppercase"
            >
              {{ t.allFontsGroup }}
            </div>
            <button
              v-for="font in filteredFonts.others"
              :key="font.name"
              type="button"
              class="text-[12px] px-2.5 py-1.5 text-left rounded-lg flex gap-2 w-full cursor-pointer transition-colors items-center justify-between"
              :class="modelValue === font.name
                ? 'bg-md-secondary-container text-md-on-secondary-container font-semibold'
                : 'text-md-on-surface hover:bg-md-surface-low'"
              @click="selectFont(font.name)"
            >
              <span class="truncate" :style="{ fontFamily: `'${font.name}', sans-serif` }">
                {{ font.name }}
              </span>
              <span v-if="modelValue === font.name" class="i-material-symbols-check-rounded text-[14px] shrink-0" />
            </button>
          </template>

          <div v-if="totalCount === 0" class="text-[11px] text-md-on-surface-variant px-2.5 py-3 text-center">
            {{ t.noFontsFound }}
          </div>
        </template>
      </div>
    </div>
  </div>
</template>
