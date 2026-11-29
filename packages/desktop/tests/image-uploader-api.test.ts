import { expect, test } from 'bun:test'

import { BackendConnection } from '../src/backend-connection'
import { ChatAggregator } from '../src/chat/aggregator'
import { createDesktopApi, type DesktopApi } from '../src/gpuix/backend/api'
import { createDesktopEvents } from '../src/gpuix/backend/events'
import { initDb } from '../src/store/db'
import { WatchedChannelManager } from '../src/watched-channels/manager'

// The browser launcher is a test seam of the implementation, not a bridge argument.
const connectArguments: Parameters<DesktopApi['connectTwirImageUploader']> extends [
  { signal: AbortSignal },
]
  ? 1
  : never = 1

test('the flat desktop API exposes clipboard upload settings and actions', async () => {
  const database = initDb(':memory:')
  try {
    const api = createDesktopApi({
      aggregator: new ChatAggregator(),
      backendConn: new BackendConnection('image-uploader-test'),
      currentStatuses: new Map(),
      events: createDesktopEvents(),
      watchedChannelManager: new WatchedChannelManager(),
      openBrowser() {
        throw new Error('This fixture does not open a browser.')
      },
    })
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
