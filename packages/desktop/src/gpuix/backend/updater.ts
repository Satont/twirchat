/**
 * Velopack auto-updater for the Bun/GPUIX build.
 *
 * Release contract:
 *   package id  dev.twirchat.app
 *   channels    linux-x64 / win-x64 / osx-x64 / osx-arm64 (baked into the package manifest at
 *               `vpk pack -c <channel>`; UpdateManager reads it from there)
 *   feed        GitHub Releases `releases.<channel>.json` on Satont/twirchat
 *
 * Dev builds (APP_VERSION === 'dev') and unpackaged runs are a no-op.
 */

import { dirname, join } from 'node:path'

import { logger } from '@twirchat/shared/logger'
import type { UpdateInfo, UpdateManager } from 'velopack'

import { APP_VERSION } from '../../build-info'
import { t } from '../../i18n'
import { RELEASE_REPOSITORY_URL } from '../../release-urls'
import { getDbPath } from '../../runtime-config'
import { prepareLinuxUpdateLocator } from '../../services/linux-update-runtime'
import { readSettingValue, writeSettingValue } from '../../store/settings-kv'
import type { DesktopEvents } from './events'
import { updaterErrorMessage } from './updater-error'

const log = logger('updater')

const AUTO_CHECK_INTERVAL_MS = 10 * 60 * 1000
const SKIPPED_UPDATE_KEY = 'gpuix_ui_skipped_update_sha256'

export interface CheckForUpdateResult {
  updateAvailable: boolean
  version?: string
  currentVersion: string
}

export interface Updater {
  check(): Promise<CheckForUpdateResult>
  startAutoChecks(isEnabled: () => boolean, intervalMs?: number): () => void
  download(): Promise<{ success: boolean; error?: string }>
  apply(): Promise<void>
  skip(hash: string): Promise<void>
}

type UpdaterManager = Pick<
  UpdateManager,
  | 'getAppId'
  | 'getCurrentVersion'
  | 'checkForUpdatesAsync'
  | 'downloadUpdateAsync'
  | 'waitExitThenApplyUpdate'
>

type DownloadResult = Awaited<ReturnType<Updater['download']>>

type UpdateState =
  | { kind: 'idle' }
  | { kind: 'available' | 'ready'; info: UpdateInfo }
  | { kind: 'downloading'; info: UpdateInfo; result: Promise<DownloadResult> }
  | { kind: 'applying'; info: UpdateInfo; result: Promise<void> }

export interface UpdaterRuntime {
  version: string
  createManager(): UpdaterManager | null | Promise<UpdaterManager | null>
  prepareApplyManager(manager: UpdaterManager): Promise<UpdaterManager>
  getSkippedHash(): string | null
  setSkippedHash(hash: string): void
}

const defaultRuntime: UpdaterRuntime = {
  version: APP_VERSION,
  createManager: async () => {
    const { GithubSource, UpdateManager } = await import('velopack')
    return new UpdateManager(new GithubSource(RELEASE_REPOSITORY_URL))
  },
  prepareApplyManager: async (manager) => {
    if (process.platform !== 'linux') return manager
    const appImage = process.env.APPIMAGE
    if (!appImage) throw new Error(t('runtime.updater.appImageRequired'))
    const locator = await prepareLinuxUpdateLocator({
      appImage,
      currentBinaryDir: dirname(process.execPath),
      runtimeDirectory: join(dirname(getDbPath()), 'update-runtime'),
      packagesDirectory: join('/var/tmp/velopack', manager.getAppId(), 'packages'),
    })
    const { GithubSource, UpdateManager } = await import('velopack')
    return new UpdateManager(new GithubSource(RELEASE_REPOSITORY_URL), undefined, locator)
  },
  getSkippedHash: () => readSettingValue(SKIPPED_UPDATE_KEY),
  setSkippedHash: (hash) => writeSettingValue({ key: SKIPPED_UPDATE_KEY, value: hash }),
}

export function createUpdater(
  events: DesktopEvents,
  scheduleUpdateExit?: () => void,
  runtime = defaultRuntime,
): Updater {
  let manager: UpdaterManager | null | undefined
  let managerPromise: Promise<UpdaterManager | null> | null = null
  let state: UpdateState = { kind: 'idle' }
  let downloadProgress = 0
  let checking: { result: Promise<CheckForUpdateResult>; visibility: { manual: boolean } } | null =
    null

  const resolveManagerSync = (): UpdaterManager | null | undefined => {
    if (runtime.version === 'dev') return null
    if (manager !== undefined) return manager
    if (managerPromise) return undefined
    try {
      const created = runtime.createManager()
      if (created instanceof Promise) {
        managerPromise = created
          .then((resolved) => {
            manager = resolved
            return resolved
          })
          .catch((error: unknown) => {
            // Not an installed/packaged app (no Velopack locator) — no updates.
            log.warn('update manager unavailable', { error: String(error) })
            manager = null
            return null
          })
        return undefined
      }
      manager = created
      return created
    } catch (error) {
      // Not an installed/packaged app (no Velopack locator) — no updates.
      log.warn('update manager unavailable', { error: String(error) })
      manager = null
      return null
    }
  }

  const getManager = async (): Promise<UpdaterManager | null> => {
    const immediate = resolveManagerSync()
    if (immediate !== undefined) return immediate
    return (await managerPromise) ?? null
  }

  const emit = (status: string, message: string, extra?: { progress?: number; hash?: string }) => {
    events.emit('update_status', { status, message, ...extra })
  }

  const currentResult = (currentVersion: string): CheckForUpdateResult =>
    state.kind === 'idle'
      ? { updateAvailable: false, currentVersion }
      : { updateAvailable: true, version: state.info.TargetFullRelease.Version, currentVersion }

  const check = (manual: boolean): Promise<CheckForUpdateResult> => {
    if (runtime.version === 'dev') {
      return Promise.resolve({ updateAvailable: false, currentVersion: runtime.version })
    }
    if (state.kind === 'downloading' || state.kind === 'applying') {
      const currentVersion = manager?.getCurrentVersion() ?? runtime.version
      // A manual check re-shows a closed toast; replay where the update stands.
      if (manual) {
        emit('checking', t('runtime.updater.checking'))
        const hash = state.info.TargetFullRelease.SHA256
        if (state.kind === 'downloading')
          emit('downloading', t('runtime.updater.downloading'), {
            progress: downloadProgress,
            hash,
          })
        else emit('applying', t('runtime.updater.applying'), { hash })
      }
      return Promise.resolve(currentResult(currentVersion))
    }
    if (checking) {
      if (manual) checking.visibility.manual = true
      return checking.result
    }

    const visibility = { manual }
    const result = Promise.resolve().then(async () => {
      const immediate = resolveManagerSync()
      const mgr = immediate !== undefined ? immediate : await getManager()
      const currentVersion = mgr?.getCurrentVersion() ?? runtime.version
      if (!mgr) return { updateAvailable: false, currentVersion }
      if (visibility.manual) emit('checking', t('runtime.updater.checking'))
      try {
        const info = await mgr.checkForUpdatesAsync()
        if (!info || runtime.getSkippedHash() === info.TargetFullRelease.SHA256) {
          const hadAvailableUpdate = state.kind === 'available'
          state = { kind: 'idle' }
          if (visibility.manual) emit('no-update', t('runtime.updater.upToDate'))
          else if (hadAvailableUpdate) emit('idle', '')
          return { updateAvailable: false, currentVersion }
        }
        const target = info.TargetFullRelease
        const ready =
          state.kind === 'ready' && state.info.TargetFullRelease.SHA256 === target.SHA256
        state = { kind: ready ? 'ready' : 'available', info }
        if (visibility.manual)
          emit(
            ready ? 'download-complete' : 'update-available',
            ready
              ? t('runtime.updater.downloaded')
              : t('runtime.updater.available', { version: target.Version }),
            { hash: target.SHA256 },
          )
        return { updateAvailable: true, version: target.Version, currentVersion }
      } catch (error) {
        if (visibility.manual)
          emit('update-error', updaterErrorMessage(error, 'runtime.updater.checkFailed'))
        else log.warn('Automatic update check failed', { error: String(error) })
        return { updateAvailable: false, currentVersion }
      } finally {
        checking = null
      }
    })
    checking = { result, visibility }
    return result
  }

  const updater: Updater = {
    check: () => check(true),

    startAutoChecks(isEnabled, intervalMs = AUTO_CHECK_INTERVAL_MS) {
      if (runtime.version === 'dev' || manager === null) return () => {}
      let stopped = false
      let timer: ReturnType<typeof setTimeout> | undefined
      const run = async () => {
        if (
          state.kind !== 'ready' &&
          state.kind !== 'downloading' &&
          state.kind !== 'applying' &&
          isEnabled()
        ) {
          const result = await check(false)
          if (!stopped && result.updateAvailable && isEnabled()) await updater.download()
        }
      }
      const tick = () => {
        void run()
          .finally(() => {
            if (!stopped && manager !== null) {
              timer = setTimeout(tick, intervalMs)
              timer.unref()
            }
          })
          .catch((error) => log.warn('Automatic update failed', { error: String(error) }))
      }
      tick()
      return () => {
        stopped = true
        if (timer) clearTimeout(timer)
      }
    },

    async download() {
      if (checking) await checking.result
      if (state.kind === 'downloading') return state.result
      if (state.kind === 'ready' || state.kind === 'applying') return { success: true }
      const immediate = resolveManagerSync()
      const mgr = immediate !== undefined ? immediate : await getManager()
      if (!mgr || state.kind !== 'available')
        return { success: false, error: t('runtime.updater.noUpdateToDownload') }
      const info = state.info
      const hash = info.TargetFullRelease.SHA256
      const result = Promise.resolve().then(async (): Promise<DownloadResult> => {
        downloadProgress = 0
        emit('downloading', t('runtime.updater.downloading'), { progress: 0, hash })
        try {
          await mgr.downloadUpdateAsync(info, (perc) => {
            if (state.kind === 'downloading' && state.info === info && state.result === result) {
              downloadProgress = perc
              emit('downloading', t('runtime.updater.downloading'), { progress: perc, hash })
            }
          })
          state = { kind: 'ready', info }
          emit('download-complete', t('runtime.updater.downloaded'), { hash })
          return { success: true }
        } catch (error) {
          state = { kind: 'available', info }
          emit('update-error', updaterErrorMessage(error, 'runtime.updater.downloadFailed'))
          return { success: false, error: String(error) }
        }
      })
      state = { kind: 'downloading', info, result }
      return result
    },

    async apply() {
      if (state.kind === 'applying') return state.result
      if (!scheduleUpdateExit || checking || state.kind !== 'ready') return
      const immediate = resolveManagerSync()
      const mgr = immediate !== undefined ? immediate : await getManager()
      if (!mgr) return
      const info = state.info
      const result = Promise.resolve().then(async (): Promise<void> => {
        try {
          const applyManager = await runtime.prepareApplyManager(mgr)
          emit('applying', t('runtime.updater.applying'))
          // Updater waits for this process to exit (up to 60s), applies, restarts.
          applyManager.waitExitThenApplyUpdate(info, false, true)
          scheduleUpdateExit()
        } catch (error) {
          state = { kind: 'ready', info }
          emit('update-error', updaterErrorMessage(error, 'runtime.updater.installFailed'))
        }
      })
      state = { kind: 'applying', info, result }
      return result
    },

    async skip(hash) {
      if (state.kind === 'downloading' || state.kind === 'applying') return
      runtime.setSkippedHash(hash)
      if (state.kind !== 'idle' && state.info.TargetFullRelease.SHA256 === hash)
        state = { kind: 'idle' }
    },
  }
  return updater
}
