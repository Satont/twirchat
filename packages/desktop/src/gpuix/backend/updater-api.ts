import { APP_VERSION } from '../../build-info'
import { t } from '../../i18n'
import type { Updater } from './updater'

type UpdateActions = Pick<Updater, 'check' | 'download' | 'apply' | 'skip'>

export function createUpdaterApi(updater: UpdateActions | undefined) {
  return {
    getAppVersion: async () => APP_VERSION,
    checkForUpdate: async (): ReturnType<Updater['check']> =>
      updater?.check() ?? { updateAvailable: false, currentVersion: APP_VERSION },
    downloadUpdate: async (): ReturnType<Updater['download']> =>
      updater?.download() ?? { success: false, error: t('runtime.updater.noUpdateToDownload') },
    applyUpdate: async () => updater?.apply(),
    skipUpdate: async ({ hash }: { hash: string }) => updater?.skip(hash),
  }
}

export type UpdaterApi = ReturnType<typeof createUpdaterApi>
