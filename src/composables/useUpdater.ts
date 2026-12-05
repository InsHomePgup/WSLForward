import type { Update } from '@tauri-apps/plugin-updater'
import { getVersion } from '@tauri-apps/api/app'
import { invoke } from '@tauri-apps/api/core'
import { relaunch } from '@tauri-apps/plugin-process'
import { check } from '@tauri-apps/plugin-updater'
import { ref, shallowRef } from 'vue'
import { isDemoMode } from '../demo/mockSnapshot'
import { formatMsg, useI18n } from '../i18n'
import { isTauriRuntime, useForwardStore } from './useForwardStore'
import { useToast } from './useToast'

const currentVersion = ref('')
const checking = ref(false)
const downloading = ref(false)
const progressPercent = ref(0)
const availableUpdate = shallowRef<Update | null>(null)
const lastError = ref('')
const dialogOpen = ref(false)
const checkedOnce = ref(false)

export function useUpdater() {
  const { t } = useI18n()
  const { showToast } = useToast()
  const store = useForwardStore()

  async function loadVersion() {
    if (isDemoMode()) {
      currentVersion.value = '2.0.0'
      return
    }
    if (!isTauriRuntime())
      return
    try {
      currentVersion.value = await getVersion()
    }
    catch {
      currentVersion.value = ''
    }
  }

  async function checkForUpdate(silent = false) {
    if (!isTauriRuntime() || checking.value || downloading.value)
      return
    checking.value = true
    lastError.value = ''
    try {
      const update = await check()
      availableUpdate.value = update
      checkedOnce.value = true
      if (update) {
        store.clog(`Update available: v${update.version}`)
        if (!silent)
          showToast(formatMsg(t.value.updateAvailable, { version: update.version }), 'info')
      }
      else if (!silent) {
        showToast(t.value.upToDate, 'success')
      }
    }
    catch (e) {
      const msg = String(e)
      lastError.value = msg
      checkedOnce.value = true
      store.clog(`Update check failed: ${msg}`, silent ? 'warn' : 'error')
      if (!silent)
        showToast(`${t.value.updateFailed}: ${msg}`, 'error')
    }
    finally {
      checking.value = false
    }
  }

  async function installUpdate() {
    const update = availableUpdate.value
    if (!update || downloading.value)
      return
    downloading.value = true
    progressPercent.value = 0
    lastError.value = ''
    let totalBytes = 0
    let downloadedBytes = 0
    try {
      await invoke('prepare_for_update')
      await update.downloadAndInstall((event) => {
        if (event.event === 'Started') {
          totalBytes = event.data.contentLength ?? 0
          downloadedBytes = 0
          progressPercent.value = 0
        }
        else if (event.event === 'Progress') {
          downloadedBytes += event.data.chunkLength
          if (totalBytes > 0)
            progressPercent.value = Math.min(100, Math.round((downloadedBytes / totalBytes) * 100))
        }
        else if (event.event === 'Finished') {
          progressPercent.value = 100
        }
      })
      await relaunch()
    }
    catch (e) {
      const msg = String(e)
      lastError.value = msg
      store.clog(`Update install failed: ${msg}`, 'error')
      showToast(`${t.value.updateFailed}: ${msg}`, 'error')
      downloading.value = false
    }
  }

  function openUpdateDialog(autoCheck = true) {
    dialogOpen.value = true
    if (autoCheck && !availableUpdate.value && !checking.value && !downloading.value)
      checkForUpdate(true)
  }

  function closeUpdateDialog() {
    dialogOpen.value = false
  }

  return {
    currentVersion,
    checking,
    downloading,
    progressPercent,
    availableUpdate,
    lastError,
    dialogOpen,
    checkedOnce,
    loadVersion,
    checkForUpdate,
    installUpdate,
    openUpdateDialog,
    closeUpdateDialog,
  }
}
