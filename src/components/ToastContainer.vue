<script setup lang="ts">
import type { ToastLevel } from '../types'
import { useToast } from '../composables/useToast'

const { toasts, dismissToast } = useToast()

function iconFor(level: ToastLevel): string {
  if (level === 'success')
    return 'i-material-symbols-check-circle-rounded'
  if (level === 'warning')
    return 'i-material-symbols-warning-rounded'
  if (level === 'error')
    return 'i-material-symbols-error-rounded'
  return 'i-material-symbols-info-rounded'
}

function classFor(level: ToastLevel): string {
  if (level === 'success')
    return 'bg-md-success-container text-md-on-success-container border-md-success/30'
  if (level === 'warning')
    return 'bg-md-warning-container text-md-on-warning-container border-md-warning/30'
  if (level === 'error')
    return 'bg-md-error-container text-md-on-error-container border-md-error/30'
  return 'bg-md-surface-lowest text-md-on-surface border-md-outline-variant'
}
</script>

<template>
  <Teleport to="body">
    <div class="flex flex-col gap-2 max-w-sm pointer-events-none bottom-4 right-4 fixed z-50">
      <TransitionGroup
        enter-active-class="transition duration-200 ease-out"
        enter-from-class="translate-y-2 opacity-0"
        enter-to-class="translate-y-0 opacity-100"
        leave-active-class="transition duration-150 ease-in"
        leave-from-class="opacity-100"
        leave-to-class="translate-y-2 opacity-0"
      >
        <div
          v-for="item in toasts"
          :key="item.id"
          class="text-[12px] font-medium px-3.5 py-2.5 border rounded-2xl flex gap-2.5 pointer-events-auto shadow-lg items-center"
          :class="classFor(item.level)"
        >
          <span :class="iconFor(item.level)" class="text-[18px] shrink-0" />
          <span class="leading-snug flex-1">{{ item.message }}</span>
          <button
            type="button"
            class="opacity-70 flex cursor-pointer items-center hover:opacity-100"
            @click="dismissToast(item.id)"
          >
            <span class="i-material-symbols-close-rounded text-[15px]" />
          </button>
        </div>
      </TransitionGroup>
    </div>
  </Teleport>
</template>
