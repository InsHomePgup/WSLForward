import type { ToastItem, ToastLevel } from '../types'
import { ref } from 'vue'

const toasts = ref<ToastItem[]>([])
let nextId = 1

export function useToast() {
  function dismissToast(id: number) {
    toasts.value = toasts.value.filter(t => t.id !== id)
  }

  function showToast(message: string, level: ToastLevel = 'info', duration = 3500) {
    const id = nextId++
    toasts.value = [
      ...toasts.value.slice(-3),
      { id, message, level },
    ]
    if (duration > 0) {
      window.setTimeout(() => {
        dismissToast(id)
      }, duration)
    }
  }

  return {
    toasts,
    showToast,
    dismissToast,
  }
}
