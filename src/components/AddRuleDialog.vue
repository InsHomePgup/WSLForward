<script setup lang="ts">
import { onKeyStroke } from '@vueuse/core'
import { computed, ref, watch } from 'vue'
import { useForwardStore } from '../composables/useForwardStore'
import { useI18n } from '../i18n'
import M3Switch from './M3Switch.vue'

const props = defineProps<{
  open: boolean
}>()

const emit = defineEmits<{
  (e: 'close'): void
}>()

const { t } = useI18n()
const store = useForwardStore()

const listenAddr = ref('0.0.0.0')
const listenPort = ref('')
const connectAddr = ref('')
const connectPort = ref('')
const allowLan = ref(false)
const formError = ref('')
const connectPortManuallySet = ref(false)

const unforwardedWslPorts = computed(() =>
  store.wslPorts.value.filter(p => !store.forwardedConnectPorts.value.has(p)).slice(0, 12),
)

watch(() => props.open, (isOpen) => {
  if (isOpen) {
    formError.value = ''
    listenAddr.value = '0.0.0.0'
    listenPort.value = ''
    connectAddr.value = store.wslIp.value
    connectPort.value = ''
    allowLan.value = false
    connectPortManuallySet.value = false
  }
})

watch(listenPort, (val) => {
  if (!connectPortManuallySet.value)
    connectPort.value = val
})

watch(connectPort, (val) => {
  connectPortManuallySet.value = val !== listenPort.value
})

onKeyStroke('Escape', () => {
  if (props.open && !store.isBusy('addRule'))
    emit('close')
})

function pickPort(port: number) {
  const p = String(port)
  listenPort.value = p
  connectPort.value = p
  connectPortManuallySet.value = false
}

async function handleSubmit() {
  formError.value = ''
  const err = await store.addRule({
    listenAddr: listenAddr.value,
    listenPort: listenPort.value,
    connectAddr: connectAddr.value,
    connectPort: connectPort.value,
    allowLan: allowLan.value,
  })
  if (err)
    formError.value = err
  else
    emit('close')
}
</script>

<template>
  <Teleport to="body">
    <Transition
      enter-active-class="transition duration-150 ease-out"
      enter-from-class="opacity-0"
      enter-to-class="opacity-100"
      leave-active-class="transition duration-120 ease-in"
      leave-from-class="opacity-100"
      leave-to-class="opacity-0"
    >
      <div
        v-if="open"
        class="p-4 bg-black/45 flex items-center inset-0 justify-center fixed z-50 backdrop-blur-[2px]"
        @click.self="!store.isBusy('addRule') && emit('close')"
      >
        <div class="p-6 border border-md-outline-variant/60 rounded-[28px] bg-md-surface-lowest flex flex-col gap-5 max-w-lg w-full shadow-2xl">
          <div class="flex gap-3 items-start justify-between">
            <div>
              <h2 class="text-[18px] text-md-on-surface font-semibold m-0">
                {{ t.addRuleTitle }}
              </h2>
              <p class="text-[12px] text-md-on-surface-variant m-0 mt-1">
                {{ t.addRuleSubtitle }}
              </p>
            </div>
            <button
              type="button"
              class="m3-icon-btn"
              :disabled="store.isBusy('addRule')"
              @click="emit('close')"
            >
              <span class="i-material-symbols-close-rounded text-[18px]" />
            </button>
          </div>

          <div class="flex flex-col gap-4">
            <div class="p-3.5 rounded-2xl bg-md-surface-low flex flex-col gap-2">
              <div class="flex items-center justify-between">
                <span class="text-[11px] text-md-on-surface-variant tracking-wide font-semibold uppercase">
                  {{ t.listenSection }}
                </span>
                <div class="flex gap-1 items-center">
                  <button
                    v-for="addr in ['0.0.0.0', '127.0.0.1']"
                    :key="addr"
                    type="button"
                    class="text-[10px] font-mono px-2 py-0.5 rounded-full cursor-pointer transition-colors"
                    :class="listenAddr === addr
                      ? 'bg-md-primary-container text-md-on-primary-container font-semibold'
                      : 'bg-md-surface-lowest text-md-on-surface-variant hover:text-md-on-surface'"
                    @click="listenAddr = addr"
                  >
                    {{ addr }}
                  </button>
                </div>
              </div>

              <div class="gap-2.5 grid grid-cols-3">
                <input
                  v-model="listenAddr"
                  :placeholder="t.listenAddrPlaceholder"
                  class="m3-input font-mono col-span-2"
                >
                <input
                  v-model="listenPort"
                  :placeholder="t.portPlaceholder"
                  class="m3-input font-mono"
                  @keyup.enter="handleSubmit"
                >
              </div>
            </div>

            <div class="p-3.5 rounded-2xl bg-md-surface-low flex flex-col gap-2">
              <div class="flex items-center justify-between">
                <span class="text-[11px] text-md-on-surface-variant tracking-wide font-semibold uppercase">
                  {{ t.connectSection }}
                </span>
                <button
                  v-if="store.wslIp.value"
                  type="button"
                  class="text-[10px] text-md-on-primary-container font-semibold px-2.5 py-0.5 rounded-full bg-md-primary-container cursor-pointer hover:brightness-97"
                  @click="connectAddr = store.wslIp.value"
                >
                  {{ t.useWslIp }} ({{ store.wslIp.value }})
                </button>
              </div>

              <div class="gap-2.5 grid grid-cols-3">
                <input
                  v-model="connectAddr"
                  :placeholder="t.connectAddrPlaceholder"
                  class="m3-input font-mono col-span-2"
                >
                <input
                  v-model="connectPort"
                  :placeholder="t.portPlaceholder"
                  class="m3-input font-mono"
                  @keyup.enter="handleSubmit"
                >
              </div>
            </div>

            <div v-if="unforwardedWslPorts.length > 0" class="flex flex-col gap-1.5">
              <span class="text-[11px] text-md-on-surface-variant font-medium">
                {{ t.quickPickWslPorts }}
              </span>
              <div class="flex flex-wrap gap-1.5">
                <button
                  v-for="p in unforwardedWslPorts"
                  :key="p"
                  type="button"
                  class="text-[11px] text-md-on-surface font-mono px-2.5 py-0.5 border border-md-outline-variant rounded-full cursor-pointer transition-colors hover:border-md-primary hover:bg-md-primary-container/50"
                  @click="pickPort(p)"
                >
                  :{{ p }}
                </button>
              </div>
            </div>

            <div class="px-3.5 py-2.5 border border-md-outline-variant/60 rounded-2xl flex items-center justify-between">
              <span class="text-[12px] text-md-on-surface font-medium">{{ t.allowLanOnCreate }}</span>
              <M3Switch v-model="allowLan" :aria-label="t.allowLanOnCreate" />
            </div>

            <div
              v-if="formError"
              class="text-[12px] text-md-on-error-container px-3 py-2 rounded-xl bg-md-error-container flex gap-2 items-center"
            >
              <span class="i-material-symbols-error-outline-rounded text-[16px] shrink-0" />
              <span>{{ formError }}</span>
            </div>
          </div>

          <div class="pt-1 flex gap-2 items-center justify-end">
            <button
              type="button"
              class="m3-btn-text"
              :disabled="store.isBusy('addRule')"
              @click="emit('close')"
            >
              {{ t.cancel }}
            </button>
            <button
              type="button"
              class="m3-btn-filled"
              :disabled="store.isBusy('addRule')"
              @click="handleSubmit"
            >
              <span
                v-if="store.isBusy('addRule')"
                class="i-material-symbols-progress-activity text-[15px] animate-spin"
              />
              <span>{{ t.createRule }}</span>
            </button>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
