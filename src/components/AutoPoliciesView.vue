<script setup lang="ts">
import type { AutoForwardPolicy, PolicyMatchType } from '../types'
import { computed, ref } from 'vue'
import { useForwardStore } from '../composables/useForwardStore'
import { formatMsg, useI18n } from '../i18n'
import M3Switch from './M3Switch.vue'

const emit = defineEmits<{
  (e: 'openCreatePolicy'): void
  (e: 'openEditPolicy', policy: AutoForwardPolicy): void
}>()

const { t } = useI18n()
const store = useForwardStore()

const deleteTarget = ref<AutoForwardPolicy | null>(null)
const deleteCleanupRules = ref(true)

const watcherLabel = computed(() => {
  if (store.watcherStatus.value === 'running')
    return t.value.watcherRunning
  if (store.watcherStatus.value === 'paused')
    return t.value.watcherPaused
  return t.value.watcherSleeping
})

function matchTypeLabel(mt: PolicyMatchType): string {
  if (mt === 'port_range')
    return t.value.matchPortRange
  if (mt === 'process')
    return t.value.matchProcess
  if (mt === 'docker_project')
    return t.value.matchDockerProject
  return t.value.matchDistro
}

function matchCriteriaSummary(pol: AutoForwardPolicy): string {
  if (pol.match_type === 'port_range')
    return pol.ports
  if (pol.match_type === 'process')
    return pol.process_patterns.join(', ')
  if (pol.match_type === 'docker_project')
    return pol.docker_projects.join(', ')
  return pol.distros.join(', ')
}

function matchedLiveServices(policyId: string) {
  return store.services.value.filter(s => s.policy_id === policyId && s.wsl_live)
}

function requestDelete(pol: AutoForwardPolicy) {
  deleteTarget.value = pol
  deleteCleanupRules.value = true
}

async function confirmDelete() {
  if (!deleteTarget.value)
    return
  await store.deletePolicy(deleteTarget.value.id, deleteCleanupRules.value)
  deleteTarget.value = null
}
</script>

<template>
  <section class="p-5 flex flex-col gap-4 h-full overflow-hidden">
    <div class="flex shrink-0 flex-wrap gap-3 items-start justify-between">
      <div>
        <div class="flex gap-2.5 items-center">
          <h1 class="text-[20px] text-md-on-surface tracking-tight font-semibold m-0">
            {{ t.policiesTitle }}
          </h1>
          <span class="text-[11px] text-md-on-surface-variant font-semibold px-2.5 py-0.5 rounded-full bg-md-surface-container">
            {{ watcherLabel }}
          </span>
        </div>
        <p class="text-[12px] text-md-on-surface-variant m-0 mt-0.5">
          {{ t.policiesSubtitle }}
        </p>
      </div>

      <div class="flex gap-2 items-center">
        <button
          type="button"
          class="m3-btn-outlined h-9"
          :disabled="!store.adminStatus.value || store.isBusy('updateSettings')"
          @click="store.toggleAutoPaused()"
        >
          <span
            class="text-[16px]"
            :class="store.settings.value.auto_forward_paused ? 'i-material-symbols-play-arrow-rounded' : 'i-material-symbols-pause-rounded'"
          />
          <span>{{ store.settings.value.auto_forward_paused ? t.resumeAutoForward : t.pauseAutoForward }}</span>
        </button>

        <button
          type="button"
          class="m3-btn-filled h-9"
          :disabled="!store.adminStatus.value"
          @click="emit('openCreatePolicy')"
        >
          <span class="i-material-symbols-add-rounded text-[16px]" />
          <span>{{ t.newPolicy }}</span>
        </button>
      </div>
    </div>

    <div class="pr-1 flex flex-1 flex-col gap-4 overflow-y-auto">
      <div
        v-if="store.policies.value.length === 0"
        class="p-8 text-center m3-card flex flex-col items-center justify-center"
      >
        <div class="text-md-primary mb-3 rounded-2xl bg-md-primary-container/60 flex h-14 w-14 items-center justify-center">
          <span class="i-material-symbols-auto-awesome-rounded text-3xl" />
        </div>
        <h2 class="text-[15px] text-md-on-surface font-semibold m-0">
          {{ t.noPoliciesTitle }}
        </h2>
        <p class="text-[12px] text-md-on-surface-variant leading-relaxed m-0 mt-1 max-w-sm">
          {{ t.noPoliciesDesc }}
        </p>
        <button
          type="button"
          class="m3-btn-filled mt-4"
          :disabled="!store.adminStatus.value"
          @click="emit('openCreatePolicy')"
        >
          <span class="i-material-symbols-add-rounded text-[16px]" />
          <span>{{ t.newPolicy }}</span>
        </button>
      </div>

      <div v-else class="gap-3 grid grid-cols-[repeat(auto-fill,minmax(340px,1fr))]">
        <div
          v-for="pol in store.policies.value"
          :key="pol.id"
          class="p-4 m3-card flex flex-col gap-3 justify-between"
          :class="!pol.enabled ? 'opacity-65' : ''"
        >
          <div class="flex gap-2 items-start justify-between">
            <div class="min-w-0">
              <div class="flex flex-wrap gap-2 items-center">
                <span class="text-[14px] text-md-on-surface font-semibold truncate">
                  {{ pol.name }}
                </span>
                <span class="text-[10px] text-md-on-secondary-container font-semibold px-2 py-0.5 rounded-full bg-md-secondary-container">
                  {{ matchTypeLabel(pol.match_type) }}
                </span>
                <span
                  class="text-[10px] font-semibold px-2 py-0.5 rounded-full"
                  :class="pol.visibility === 'lan'
                    ? 'bg-md-primary-container text-md-on-primary-container'
                    : 'bg-md-surface-container text-md-on-surface-variant'"
                >
                  {{ pol.visibility === 'lan' ? t.visLan : t.visLocal }}
                </span>
              </div>

              <div class="text-[12px] text-md-on-surface font-mono mt-1.5">
                {{ matchCriteriaSummary(pol) }}
              </div>
            </div>

            <M3Switch
              :model-value="pol.enabled"
              :disabled="!store.adminStatus.value || store.isBusy('savePolicy')"
              :aria-label="pol.name"
              @toggle="store.togglePolicy(pol)"
            />
          </div>

          <div class="text-[11px] text-md-on-surface-variant flex flex-wrap gap-x-3 gap-y-1 items-center">
            <span>{{ t.policyGracePeriod }}: {{ pol.grace_period_secs }}s</span>
            <span v-if="pol.exclude_ports.length > 0">{{ t.policyExcludePorts }}: {{ pol.exclude_ports.join(',') }}</span>
            <span v-if="pol.include_loopback">127.0.0.1 ✓</span>
            <span v-if="pol.auto_avoid_conflict">{{ t.conflictAvoid }} ✓</span>
          </div>

          <div class="flex flex-wrap gap-1.5 items-center justify-between">
            <div class="flex flex-wrap gap-1 items-center">
              <span class="text-[11px] text-md-on-surface-variant font-medium">
                {{ formatMsg(t.policyMatchedCount, { n: matchedLiveServices(pol.id).length }) }}
              </span>
              <span
                v-for="svc in matchedLiveServices(pol.id).slice(0, 5)"
                :key="svc.id"
                class="text-[10px] text-md-on-primary-container font-mono px-1.5 py-0.5 rounded-md bg-md-primary-container/70"
              >
                :{{ svc.listen_port ?? svc.connect_port }}
              </span>
            </div>

            <div class="flex gap-1 items-center">
              <button
                type="button"
                class="m3-icon-btn h-7 w-7"
                :title="t.edit"
                :disabled="!store.adminStatus.value"
                @click="emit('openEditPolicy', pol)"
              >
                <span class="i-material-symbols-edit-rounded text-[15px]" />
              </button>
              <button
                type="button"
                class="m3-icon-btn h-7 w-7 hover:text-md-on-error-container hover:bg-md-error-container"
                :title="t.delete"
                :disabled="!store.adminStatus.value || store.isBusy(`delPolicy:${pol.id}`)"
                @click="requestDelete(pol)"
              >
                <span class="i-material-symbols-delete-outline-rounded text-[15px]" />
              </button>
            </div>
          </div>
        </div>
      </div>

      <div class="p-4 m3-card flex flex-col gap-3">
        <h2 class="text-[13px] text-md-on-surface font-semibold m-0">
          {{ t.traySettingsTitle }}
        </h2>

        <div class="flex items-center justify-between">
          <span class="text-[12px] text-md-on-surface">{{ t.autoCleanupIdleLabel }}</span>
          <M3Switch
            :model-value="store.settings.value.auto_cleanup_idle_rules"
            :disabled="store.isBusy('updateSettings')"
            :aria-label="t.autoCleanupIdleLabel"
            @toggle="store.updateSettings({ ...store.settings.value, auto_cleanup_idle_rules: !store.settings.value.auto_cleanup_idle_rules })"
          />
        </div>

        <div class="flex flex-col gap-1.5">
          <div class="flex gap-2 items-center justify-between">
            <span class="text-[12px] text-md-on-surface">{{ t.closeBehaviorLabel }}</span>
            <div class="bg-md-surface-container-highest p-0.5 border border-md-outline-variant/60 rounded-lg flex">
              <button
                type="button"
                class="text-[11px] font-medium px-2.5 py-1 rounded-md transition-colors"
                :class="store.settings.value.close_behavior === 'direct_exit'
                  ? 'bg-md-primary text-md-on-primary shadow-sm'
                  : 'text-md-on-surface-variant hover:text-md-on-surface'"
                :disabled="store.isBusy('updateSettings')"
                @click="store.updateSettings({ ...store.settings.value, close_behavior: 'direct_exit', minimize_to_tray: false })"
              >
                {{ t.closeDirectExit }}
              </button>
              <button
                type="button"
                class="text-[11px] font-medium px-2.5 py-1 rounded-md transition-colors"
                :class="store.settings.value.close_behavior === 'minimize_to_tray'
                  ? 'bg-md-primary text-md-on-primary shadow-sm'
                  : 'text-md-on-surface-variant hover:text-md-on-surface'"
                :disabled="store.isBusy('updateSettings')"
                @click="store.updateSettings({ ...store.settings.value, close_behavior: 'minimize_to_tray', minimize_to_tray: true })"
              >
                {{ t.closeMinimizeTray }}
              </button>
            </div>
          </div>
          <p class="text-[11px] text-md-on-surface-variant/80 m-0">
            {{ t.closeBehaviorHint }}
          </p>
        </div>

        <div class="flex items-center justify-between">
          <span class="text-[12px] text-md-on-surface">{{ t.cleanupOnExitLabel }}</span>
          <M3Switch
            :model-value="store.settings.value.cleanup_auto_on_exit"
            :disabled="store.isBusy('updateSettings')"
            :aria-label="t.cleanupOnExitLabel"
            @toggle="store.updateSettings({ ...store.settings.value, cleanup_auto_on_exit: !store.settings.value.cleanup_auto_on_exit })"
          />
        </div>
      </div>
    </div>

    <Teleport to="body">
      <div
        v-if="deleteTarget"
        class="p-4 bg-black/45 flex items-center inset-0 justify-center fixed z-50 backdrop-blur-[2px]"
        @click.self="deleteTarget = null"
      >
        <div class="p-5 border border-md-outline-variant/60 rounded-3xl bg-md-surface-lowest flex flex-col gap-4 max-w-sm w-full shadow-2xl">
          <h3 class="text-[15px] text-md-on-surface font-semibold m-0">
            {{ formatMsg(t.deletePolicyConfirm, { name: deleteTarget.name }) }}
          </h3>
          <label class="text-[12px] text-md-on-surface flex gap-2 cursor-pointer items-center">
            <input v-model="deleteCleanupRules" type="checkbox" class="accent-md-primary rounded h-4 w-4">
            <span>{{ t.cleanupPolicyRules }}</span>
          </label>
          <div class="flex gap-2 justify-end">
            <button type="button" class="m3-btn-text" @click="deleteTarget = null">
              {{ t.cancel }}
            </button>
            <button type="button" class="m3-btn-danger" @click="confirmDelete">
              {{ t.delete }}
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </section>
</template>
