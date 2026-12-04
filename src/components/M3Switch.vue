<script setup lang="ts">
const props = defineProps<{
  modelValue: boolean
  disabled?: boolean
  loading?: boolean
  ariaLabel?: string
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', value: boolean): void
  (e: 'toggle'): void
}>()

function onClick() {
  if (props.disabled || props.loading)
    return
  emit('update:modelValue', !props.modelValue)
  emit('toggle')
}
</script>

<template>
  <button
    type="button"
    role="switch"
    :aria-checked="modelValue"
    :aria-label="ariaLabel"
    :disabled="disabled || loading"
    class="border rounded-full inline-flex shrink-0 h-6 w-11 cursor-pointer transition-all duration-200 items-center relative disabled:opacity-45 disabled:cursor-not-allowed"
    :class="modelValue
      ? 'border-md-primary bg-md-primary'
      : 'border-md-outline bg-md-surface-high'"
    @click="onClick"
  >
    <span
      class="rounded-full inline-flex shadow-sm transition-all duration-200 items-center justify-center"
      :class="[
        modelValue
          ? 'h-4.5 w-4.5 translate-x-5.5 bg-md-on-primary text-md-primary'
          : 'h-3.5 w-3.5 translate-x-1 bg-md-outline text-md-surface-lowest',
      ]"
    >
      <span
        v-if="loading"
        class="i-material-symbols-progress-activity text-[11px] animate-spin"
      />
    </span>
  </button>
</template>
