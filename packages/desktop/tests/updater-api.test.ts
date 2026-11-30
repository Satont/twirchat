import { expect, test } from 'bun:test'

import { APP_VERSION } from '../src/build-info'
import type { Updater } from '../src/gpuix/backend/updater'
import { t } from '../src/i18n'
import { createDesktopApiFixture } from './desktop-api-fixture'

test('desktop update operations have stable fallbacks without an updater', async () => {
  const api = createDesktopApiFixture('updater-test')
  expect(await api.getAppVersion()).toBe(APP_VERSION)
  expect(await api.checkForUpdate()).toEqual({
    updateAvailable: false,
    currentVersion: APP_VERSION,
  })
  expect(await api.downloadUpdate()).toEqual({
    success: false,
    error: t('runtime.updater.noUpdateToDownload'),
  })
  expect(await api.applyUpdate()).toBeUndefined()
  expect(await api.skipUpdate({ hash: 'fixture' })).toBeUndefined()
})

test('desktop update operations preserve the updater result, hash and rejections', async () => {
  const checked = { updateAvailable: true, version: '2.0.0', currentVersion: '1.0.0' }
  const failure = new Error('Could not apply the fixture update.')
  const skipped: string[] = []
  const updater: Updater = {
    async check() {
      expect(this).toBe(updater)
      return checked
    },
    startAutoChecks() {
      throw new Error('The consumer API does not start periodic checks.')
    },
    async download() {
      return { success: true }
    },
    async apply() {
      throw failure
    },
    async skip(hash) {
      skipped.push(hash)
    },
  }
  const api = createDesktopApiFixture('updater-test', { updater })
  expect(await api.checkForUpdate()).toBe(checked)
  expect(await api.downloadUpdate()).toEqual({ success: true })
  await expect(api.applyUpdate()).rejects.toBe(failure)
  await api.skipUpdate({ hash: 'fixture' })
  expect(skipped).toEqual(['fixture'])
})
