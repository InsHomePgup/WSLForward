<script setup lang="ts">
import type { AutoForwardPolicy, BatchPreview, PolicyMatchType, PortProxyRule, ServiceVisibility } from '../types'
import { onKeyStroke } from '@vueuse/core'
import { computed, ref, watch } from 'vue'
import { useForwardStore } from '../composables/useForwardStore'
import { formatMsg, useI18n } from '../i18n'
import M3Switch from './M3Switch.vue'

const props = defineProps<{
  open: boolean
  initialMode?: 'manual' | 'policy'
  editingPolicy?: AutoForwardPolicy | null
  editingRule?: PortProxyRule | null
}>()

const emit = defineEmits<{
  (e: 'close'): void
}>()

const { t } = useI18n()
const store = useForwardStore()

const mode = ref<'manual' | 'policy'>('manual')

const listenAddr = ref('0.0.0.0')
const listenPort = ref('')
const connectAddr = ref('')
const connectPort = ref('')
const allowLan = ref(false)
const conflictMode = ref<'overwrite' | 'skip' | 'avoid'>('avoid')
const preview = ref<BatchPreview | null>(null)
const formError = ref('')
const connectPortManuallySet = ref(false)

const policyName = ref('')
const matchType = ref<PolicyMatchType>('port_range')
const policyPorts = ref('5000-5100')
const policyProcesses = ref('node, python, vite')
const policyDockerProjects = ref('')
const policyDistros = ref('')
const policyExclude = ref('')
const policyVisibility = ref<ServiceVisibility>('lan')
const policyIncludeLoopback = ref(true)
const policyGraceSecs = ref(15)
const policyAutoAvoid = ref(true)

const unforwardedWslPorts = computed(() =>
  store.wslPorts.value.filter(p => !store.forwardedConnectPorts.value.has(p)).slice(0, 12),
)

const isEditingRule = computed(() => Boolean(props.editingRule))
const isEditingLoopbackBridge = computed(() => props.editingRule?.transport === 'loopback_bridge')

function parseSinglePort(raw: string): number | null {
  const s = raw.trim()
  if (!/^\d+$/.test(s))
    return null
  const n = Number(s)
  return Number.isInteger(n) && n >= 1 && n <= 65535
    ? n
    : null
}

const parsedSingleListenPort = computed(() => parseSinglePort(listenPort.value))
const parsedSingleConnectPort = computed(() => parseSinglePort(connectPort.value))

watch(() => props.open, (isOpen) => {
  if (!isOpen)
    return
  formError.value = ''
  preview.value = null
  mode.value = props.initialMode ?? 'manual'

  if (props.editingRule) {
    const r = props.editingRule
    mode.value = 'manual'
    listenAddr.value = r.transport === 'loopback_bridge'
      ? 'LAN'
      : r.listen_addr
    listenPort.value = r.listen_port
    connectAddr.value = r.connect_addr
    connectPort.value = r.connect_port
    allowLan.value = r.firewall_open || r.transport === 'loopback_bridge'
    conflictMode.value = 'avoid'
    connectPortManuallySet.value = true
  }
  else {
    listenAddr.value = '0.0.0.0'
    listenPort.value = ''
    connectAddr.value = store.wslIp.value
    connectPort.value = ''
    allowLan.value = false
    conflictMode.value = 'avoid'
    connectPortManuallySet.value = false
  }

  if (props.editingPolicy) {
    const p = props.editingPolicy
    mode.value = 'policy'
    policyName.value = p.name
    matchType.value = p.match_type
    policyPorts.value = p.ports
    policyProcesses.value = p.process_patterns.join(', ')
    policyDockerProjects.value = p.docker_projects.join(', ')
    policyDistros.value = p.distros.join(', ')
    policyExclude.value = p.exclude_ports.join(', ')
    policyVisibility.value = p.visibility
    policyIncludeLoopback.value = p.include_loopback
    policyGraceSecs.value = p.grace_period_secs
    policyAutoAvoid.value = p.auto_avoid_conflict
  }
  else {
    policyName.value = ''
    matchType.value = 'port_range'
    policyPorts.value = '5000-5100'
    policyProcesses.value = 'node, python, vite'
    policyDockerProjects.value = ''
    policyDistros.value = store.distros.value[0]?.name ?? 'Ubuntu'
    policyExclude.value = ''
    policyVisibility.value = 'lan'
    policyIncludeLoopback.value = true
    policyGraceSecs.value = 15
    policyAutoAvoid.value = true
  }
})

watch(listenPort, (val) => {
  if (!props.editingRule && !connectPortManuallySet.value)
    connectPort.value = val
})

watch(connectPort, (val) => {
  if (!props.editingRule)
    connectPortManuallySet.value = val !== listenPort.value
})

let previewTimer: number | null = null
watch([
  listenAddr,
  listenPort,
  connectPort,
  mode,
], () => {
  if (mode.value !== 'manual' || !props.open) {
    preview.value = null
    return
  }
  if (previewTimer)
    window.clearTimeout(previewTimer)

  if (props.editingRule) {
    const newLp = parsedSingleListenPort.value
    const newCp = parsedSingleConnectPort.value
    if (newLp === null || newCp === null) {
      preview.value = null
      return
    }
    const la = isEditingLoopbackBridge.value
      ? '0.0.0.0'
      : listenAddr.value.trim()
    const origLp = Number(props.editingRule.listen_port)
    if (newLp === origLp && (isEditingLoopbackBridge.value || la === props.editingRule.listen_addr)) {
      preview.value = null
      return
    }
    previewTimer = window.setTimeout(async () => {
      preview.value = await store.previewBatchRules(la, String(newLp), String(newCp), origLp)
    }, 150)
    return
  }

  const lp = listenPort.value.trim()
  if (!lp) {
    preview.value = null
    return
  }
  previewTimer = window.setTimeout(async () => {
    preview.value = await store.previewBatchRules(listenAddr.value.trim(), lp, connectPort.value.trim())
  }, 150)
})

onKeyStroke('Escape', () => {
  if (props.open && !store.isBusy('addRule') && !store.isBusy('updateRule') && !store.isBusy('savePolicy'))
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

  if (mode.value === 'policy') {
    const name = policyName.value.trim() || `${matchType.value}-${Date.now().toString().slice(-4)}`
    const excludePorts = policyExclude.value
      .split(',')
      .map(s => Number(s.trim()))
      .filter(n => Number.isInteger(n) && n >= 1 && n <= 65535)

    const policy: AutoForwardPolicy = {
      id: props.editingPolicy?.id ?? `pol-${Date.now()}`,
      name,
      enabled: props.editingPolicy?.enabled ?? true,
      match_type: matchType.value,
      ports: policyPorts.value.trim(),
      process_patterns: policyProcesses.value.split(',').map(s => s.trim()).filter(Boolean),
      docker_projects: policyDockerProjects.value.split(',').map(s => s.trim()).filter(Boolean),
      distros: policyDistros.value.split(',').map(s => s.trim()).filter(Boolean),
      exclude_ports: excludePorts,
      visibility: policyVisibility.value,
      include_loopback: policyIncludeLoopback.value,
      grace_period_secs: Math.max(0, Number(policyGraceSecs.value) || 0),
      auto_avoid_conflict: policyAutoAvoid.value,
    }
    const err = await store.savePolicy(policy)
    if (err)
      formError.value = err
    else
      emit('close')
    return
  }

  const la = listenAddr.value.trim()
  const lp = listenPort.value.trim()
  const ca = connectAddr.value.trim()
  const cp = connectPort.value.trim()

  if (props.editingRule) {
    const r = props.editingRule
    const newLp = parsedSingleListenPort.value
    const newCp = parsedSingleConnectPort.value
    if (newLp === null || newCp === null) {
      formError.value = t.value.singlePortError
      return
    }
    if (!isEditingLoopbackBridge.value && (!la || !ca)) {
      formError.value = `${t.value.missing}: ${[!la && t.value.fieldListenAddr, !ca && t.value.fieldConnectAddr].filter(Boolean).join(', ')}`
      return
    }
    const err = await store.updateRule({
      old_listen_addr: r.listen_addr,
      old_listen_port: Number(r.listen_port),
      old_transport: r.transport,
      new_listen_addr: isEditingLoopbackBridge.value ? 'LAN' : la,
      new_listen_port: newLp,
      new_connect_addr: isEditingLoopbackBridge.value ? '127.0.0.1' : ca,
      new_connect_port: newCp,
      allow_lan: isEditingLoopbackBridge.value ? true : allowLan.value,
    })
    if (err)
      formError.value = err
    else
      emit('close')
    return
  }

  if (!la || !lp || !ca) {
    formError.value = `${t.value.missing}: ${[!la && t.value.fieldListenAddr, !lp && t.value.fieldListenPort, !ca && t.value.fieldConnectAddr].filter(Boolean).join(', ')}`
    return
  }

  const pv = await store.previewBatchRules(la, lp, cp)
  if (!pv || pv.pairs.length === 0) {
    formError.value = t.value.portRangeError
    return
  }

  const rules = pv.pairs.map(([lPort, cPort]) => ({
    listen_addr: la,
    listen_port: lPort,
    connect_addr: ca,
    connect_port: cPort,
  }))

  const err = await store.addRulesBatch({
    rules,
    allowLan: allowLan.value,
    conflictMode: conflictMode.value,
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
        @click.self="!store.isBusy('addRule') && !store.isBusy('updateRule') && !store.isBusy('savePolicy') && emit('close')"
      >
        <div class="p-6 border border-md-outline-variant/60 rounded-[28px] bg-md-surface-lowest flex flex-col gap-4 max-h-[90vh] max-w-lg w-full shadow-2xl overflow-y-auto">
          <div class="flex gap-3 items-start justify-between">
            <div>
              <h2 class="text-[18px] text-md-on-surface font-semibold m-0">
                {{ isEditingRule ? t.editRuleTitle : t.addRuleTitle }}
              </h2>
              <p class="text-[12px] text-md-on-surface-variant m-0 mt-1">
                {{ isEditingRule ? t.editRuleSubtitle : t.addRuleSubtitle }}
              </p>
            </div>
            <button
              type="button"
              class="m3-icon-btn"
              @click="emit('close')"
            >
              <span class="i-material-symbols-close-rounded text-[18px]" />
            </button>
          </div>

          <div v-if="!editingPolicy && !editingRule" class="p-1 rounded-full bg-md-surface-low grid grid-cols-2">
            <button
              type="button"
              class="text-[12px] font-semibold py-1.5 rounded-full cursor-pointer transition-all"
              :class="mode === 'manual' ? 'bg-md-secondary-container text-md-on-secondary-container shadow-xs' : 'text-md-on-surface-variant'"
              @click="mode = 'manual'"
            >
              {{ t.modeManual }}
            </button>
            <button
              type="button"
              class="text-[12px] font-semibold py-1.5 rounded-full cursor-pointer transition-all"
              :class="mode === 'policy' ? 'bg-md-secondary-container text-md-on-secondary-container shadow-xs' : 'text-md-on-surface-variant'"
              @click="mode = 'policy'"
            >
              {{ t.modeAutoPolicy }}
            </button>
          </div>

          <div v-if="mode === 'manual'" class="flex flex-col gap-3.5">
            <div
              v-if="editingRule && editingRule.avoided_from !== null"
              class="text-[12px] text-md-on-warning-container px-3 py-2 rounded-2xl bg-md-warning-container/75 flex gap-2 items-center justify-between"
            >
              <div class="flex gap-2 items-center">
                <span class="i-material-symbols-info-outline-rounded text-[16px] shrink-0" />
                <span>{{ formatMsg(t.avoidedEditHint, { from: editingRule.avoided_from }) }}</span>
              </div>
              <button
                type="button"
                class="text-[11px] text-md-on-surface font-semibold px-2.5 py-0.5 rounded-full bg-md-surface-lowest shrink-0 cursor-pointer hover:brightness-97"
                @click="listenPort = String(editingRule.avoided_from)"
              >
                {{ formatMsg(t.tryOriginalPort, { port: editingRule.avoided_from }) }}
              </button>
            </div>

            <div
              v-if="isEditingLoopbackBridge"
              class="text-[12px] text-md-on-tertiary-container px-3 py-2 rounded-2xl bg-md-tertiary-container/60 flex gap-2 items-center"
            >
              <span class="i-material-symbols-info-outline-rounded text-[16px] shrink-0" />
              <span>{{ t.loopbackBridgeEditHint }}</span>
            </div>

            <div class="p-3.5 rounded-2xl bg-md-surface-low flex flex-col gap-2">
              <div class="flex items-center justify-between">
                <span class="text-[11px] text-md-on-surface-variant tracking-wide font-semibold uppercase">
                  {{ t.listenSection }}
                </span>
                <div v-if="!isEditingLoopbackBridge" class="flex gap-1 items-center">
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
                  :disabled="isEditingLoopbackBridge"
                  class="m3-input font-mono col-span-1 disabled:opacity-60"
                >
                <input
                  v-model="listenPort"
                  :placeholder="t.portPlaceholder"
                  class="m3-input font-mono col-span-2"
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
                  v-if="store.wslIp.value && !isEditingLoopbackBridge"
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
                  :disabled="isEditingLoopbackBridge"
                  class="m3-input font-mono col-span-1 disabled:opacity-60"
                >
                <input
                  v-model="connectPort"
                  :placeholder="t.connectPortPlaceholder"
                  :disabled="isEditingLoopbackBridge"
                  class="m3-input font-mono col-span-2 disabled:opacity-60"
                  @keyup.enter="handleSubmit"
                >
              </div>
            </div>

            <div v-if="!isEditingRule && unforwardedWslPorts.length > 0" class="flex flex-col gap-1.5">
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

            <div
              v-if="isEditingRule && preview && parsedSingleListenPort !== null"
              class="text-[12px] p-3 rounded-2xl flex flex-col gap-1"
              :class="(preview.existing_conflicts.length > 0 || preview.occupied_ports.length > 0 || preview.excluded_ports.length > 0)
                ? 'bg-md-warning-container/75 text-md-on-warning-container'
                : 'bg-md-success-container/75 text-md-on-success-container'"
            >
              <span v-if="preview.existing_conflicts.length > 0" class="font-semibold">
                {{ formatMsg(t.portConflictRule, { port: parsedSingleListenPort }) }}
              </span>
              <span v-else-if="preview.occupied_ports.length > 0" class="font-semibold">
                {{
                  preview.occupied_details?.[0]?.process_name
                    ? formatMsg(t.portConflictProcessPid, {
                      port: parsedSingleListenPort,
                      name: preview.occupied_details[0].process_name,
                      pid: preview.occupied_details[0].pid,
                    })
                    : formatMsg(t.portConflictPid, { port: parsedSingleListenPort, pid: preview.occupied_ports[0][1] })
                }}
              </span>
              <span v-else-if="preview.excluded_ports.length > 0" class="font-semibold">
                {{ formatMsg(t.portConflictExcluded, { port: parsedSingleListenPort }) }}
              </span>
              <span v-else class="font-semibold">
                {{ formatMsg(t.portAvailable, { port: parsedSingleListenPort }) }}
              </span>
            </div>

            <div v-else-if="!isEditingRule && preview" class="text-[12px] p-3 rounded-2xl bg-md-primary-container/35 flex flex-col gap-1.5">
              <div class="text-md-on-primary-container font-semibold">
                {{ formatMsg(t.previewSummary, { n: preview.count }) }}
              </div>
              <div
                v-if="preview.existing_conflicts.length > 0 || preview.occupied_ports.length > 0 || preview.excluded_ports.length > 0"
                class="text-[11px] text-md-on-warning-container flex flex-wrap gap-2"
              >
                <span v-if="preview.existing_conflicts.length > 0">
                  {{ formatMsg(t.previewConflicts, { n: preview.existing_conflicts.length }) }}
                </span>
                <span v-if="preview.occupied_ports.length > 0">
                  {{ formatMsg(t.previewOccupied, { n: preview.occupied_ports.length }) }}
                </span>
                <span v-if="preview.excluded_ports.length > 0">
                  {{ formatMsg(t.previewExcluded, { n: preview.excluded_ports.length }) }}
                </span>
              </div>
              <div
                v-if="preview.existing_conflicts.length > 0 || preview.occupied_ports.length > 0 || preview.excluded_ports.length > 0"
                class="pt-1 flex gap-1.5 items-center"
              >
                <span class="text-[11px] text-md-on-surface-variant">{{ t.conflictStrategyLabel }}:</span>
                <button
                  v-for="cm in ([
                    ['avoid', t.conflictAvoid],
                    ['skip', t.conflictSkip],
                    ['overwrite', t.conflictOverwrite],
                  ] as const)"
                  :key="cm[0]"
                  type="button"
                  class="text-[10px] font-semibold px-2 py-0.5 rounded-full cursor-pointer"
                  :class="conflictMode === cm[0] ? 'bg-md-primary text-md-on-primary' : 'bg-md-surface-lowest text-md-on-surface-variant'"
                  @click="conflictMode = cm[0]"
                >
                  {{ cm[1] }}
                </button>
              </div>
            </div>

            <div class="px-3.5 py-2.5 border border-md-outline-variant/60 rounded-2xl flex items-center justify-between">
              <span class="text-[12px] text-md-on-surface font-medium">{{ t.allowLanOnCreate }}</span>
              <M3Switch v-model="allowLan" :disabled="isEditingLoopbackBridge" :aria-label="t.allowLanOnCreate" />
            </div>
          </div>

          <div v-else class="flex flex-col gap-3">
            <div class="flex flex-col gap-1.5">
              <label class="text-[11px] text-md-on-surface-variant font-semibold">{{ t.policyNameLabel }}</label>
              <input v-model="policyName" :placeholder="t.policyNamePlaceholder" class="m3-input w-full">
            </div>

            <div class="flex flex-wrap gap-1.5">
              <button
                v-for="mt in ([
                  ['port_range', t.matchPortRange],
                  ['process', t.matchProcess],
                  ['docker_project', t.matchDockerProject],
                  ['distro', t.matchDistro],
                ] as [PolicyMatchType, string][])"
                :key="mt[0]"
                type="button"
                class="text-[11px] font-semibold px-3 py-1 rounded-full cursor-pointer transition-colors"
                :class="matchType === mt[0] ? 'bg-md-secondary-container text-md-on-secondary-container' : 'border border-md-outline-variant text-md-on-surface-variant'"
                @click="matchType = mt[0]"
              >
                {{ mt[1] }}
              </button>
            </div>

            <input
              v-if="matchType === 'port_range'"
              v-model="policyPorts"
              :placeholder="t.policyPortsPlaceholder"
              class="m3-input font-mono w-full"
            >
            <input
              v-else-if="matchType === 'process'"
              v-model="policyProcesses"
              :placeholder="t.policyProcessPlaceholder"
              class="m3-input font-mono w-full"
            >
            <input
              v-else-if="matchType === 'docker_project'"
              v-model="policyDockerProjects"
              :placeholder="t.policyDockerPlaceholder"
              class="m3-input font-mono w-full"
            >
            <input
              v-else
              v-model="policyDistros"
              :placeholder="t.policyDistroPlaceholder"
              class="m3-input font-mono w-full"
            >

            <div class="gap-2.5 grid grid-cols-2">
              <div class="flex flex-col gap-1">
                <label class="text-[11px] text-md-on-surface-variant font-semibold">{{ t.policyExcludePorts }}</label>
                <input v-model="policyExclude" :placeholder="t.policyExcludePlaceholder" class="m3-input font-mono w-full">
              </div>
              <div class="flex flex-col gap-1">
                <label class="text-[11px] text-md-on-surface-variant font-semibold">{{ t.policyGracePeriod }}</label>
                <input v-model.number="policyGraceSecs" type="number" min="0" max="600" class="m3-input font-mono w-full">
              </div>
            </div>

            <div class="px-3.5 py-2.5 border border-md-outline-variant/60 rounded-2xl flex items-center justify-between">
              <span class="text-[12px] text-md-on-surface font-medium">{{ t.policyTargetVisibility }}</span>
              <div class="p-0.5 rounded-full bg-md-surface-low inline-flex">
                <button
                  type="button"
                  class="text-[11px] font-semibold px-3 py-1 rounded-full cursor-pointer"
                  :class="policyVisibility === 'local' ? 'bg-md-secondary-container text-md-on-secondary-container' : 'text-md-on-surface-variant'"
                  @click="policyVisibility = 'local'"
                >
                  {{ t.visLocal }}
                </button>
                <button
                  type="button"
                  class="text-[11px] font-semibold px-3 py-1 rounded-full cursor-pointer"
                  :class="policyVisibility === 'lan' ? 'bg-md-primary text-md-on-primary' : 'text-md-on-surface-variant'"
                  @click="policyVisibility = 'lan'"
                >
                  {{ t.visLan }}
                </button>
              </div>
            </div>

            <div class="px-3.5 py-2 border border-md-outline-variant/60 rounded-2xl flex items-center justify-between">
              <span class="text-[12px] text-md-on-surface">{{ t.policyIncludeLoopback }}</span>
              <M3Switch v-model="policyIncludeLoopback" :aria-label="t.policyIncludeLoopback" />
            </div>

            <div class="px-3.5 py-2 border border-md-outline-variant/60 rounded-2xl flex items-center justify-between">
              <span class="text-[12px] text-md-on-surface">{{ t.policyAutoAvoid }}</span>
              <M3Switch v-model="policyAutoAvoid" :aria-label="t.policyAutoAvoid" />
            </div>
          </div>

          <div
            v-if="formError"
            class="text-[12px] text-md-on-error-container px-3 py-2 rounded-xl bg-md-error-container flex gap-2 items-center"
          >
            <span class="i-material-symbols-error-outline-rounded text-[16px] shrink-0" />
            <span>{{ formError }}</span>
          </div>

          <div class="pt-1 flex gap-2 items-center justify-end">
            <button
              type="button"
              class="m3-btn-text"
              @click="emit('close')"
            >
              {{ t.cancel }}
            </button>
            <button
              type="button"
              class="m3-btn-filled"
              :disabled="store.isBusy('addRule') || store.isBusy('updateRule') || store.isBusy('savePolicy')"
              @click="handleSubmit"
            >
              <span
                v-if="store.isBusy('addRule') || store.isBusy('updateRule') || store.isBusy('savePolicy')"
                class="i-material-symbols-progress-activity text-[15px] animate-spin"
              />
              <span>{{ mode === 'policy' ? t.savePolicyBtn : isEditingRule ? t.saveRuleBtn : t.createRule }}</span>
            </button>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
