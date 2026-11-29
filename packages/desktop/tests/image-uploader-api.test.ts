import { expect, test } from 'bun:test'

import type { DesktopApi } from '../src/gpuix/backend/api'
import { initDb } from '../src/store/db'
import { createDesktopApiFixture } from './desktop-api-fixture'

// The browser launcher is a test seam of the implementation, not a bridge argument.
const connectArguments: Parameters<DesktopApi['connectTwirImageUploader']> extends [
  { signal: AbortSignal },
]
  ? 1
  : never = 1

test('the flat desktop API exposes clipboard upload settings and actions', async () => {
  const database = initDb(':memory:')
  try {
    const api = createDesktopApiFixture('image-uploader-test')
    expect(api.connectTwirImageUploader.length).toBe(connectArguments)
    const initial = await api.getImageUploaderSettings()
    const settings = { ...initial, confirm: !initial.confirm }
    expect(await api.saveImageUploaderSettings(settings)).toEqual(settings)
    expect(await api.disconnectTwirImageUploader()).toEqual(settings)
    expect(await api.readClipboardUploadFile('fixture.txt')).toBeNull()
    const disabled = await api.saveImageUploaderSettings({ ...settings, enabled: false })
    await expect(
      api.uploadClipboardImage({
        image: { mimeType: 'image/png', bytes: new Uint8Array() },
        settings: disabled,
        signal: new AbortController().signal,
      }),
    ).rejects.toThrow()
  } finally {
    database.close()
  }
})
