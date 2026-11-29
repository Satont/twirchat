import { expect, test } from 'bun:test'

import { createLayoutApi } from '../src/gpuix/backend/layout-api'
import { initDb } from '../src/store/db'

test('layout UI preferences preserve raw values and notify after writing', async () => {
  const db = initDb(':memory:')
  try {
    const notifications: { key: string; value: string; stored: string | undefined }[] = []
    const api = createLayoutApi((key, value) => {
      const stored = db
        .query<{ value: string }, [string]>('SELECT value FROM settings WHERE key = ?')
        .get('gpuix_ui_example')?.value
      notifications.push({ key, value, stored })
    })
    expect(await api.getUiState({ key: 'example' })).toBeNull()
    await api.setUiState({ key: 'example', value: '' })
    expect(await api.getUiState({ key: 'example' })).toBe('')
    expect(notifications).toEqual([{ key: 'example', value: '', stored: '' }])
  } finally {
    db.close()
  }
})

test('layout tab IDs retain the legacy JSON key and malformed value fallback', async () => {
  const db = initDb(':memory:')
  try {
    const api = createLayoutApi()
    expect(await api.getTabChannelIds()).toBeNull()
    db.run('INSERT INTO settings (key, value) VALUES (?, ?)', ['tab_channel_ids', '['])
    expect(await api.getTabChannelIds()).toBeNull()
    db.run('UPDATE settings SET value = ? WHERE key = ?', ['[42]', 'tab_channel_ids'])
    expect(await api.getTabChannelIds()).toBeNull()
    await api.setTabChannelIds({ ids: ['b', 'a', 'b'] })
    expect(await api.getTabChannelIds()).toEqual(['b', 'a', 'b'])
    expect(
      db
        .query<{ value: string }, [string]>('SELECT value FROM settings WHERE key = ?')
        .get('tab_channel_ids'),
    ).toEqual({ value: '["b","a","b"]' })
    db.run('DROP TABLE settings')
    await expect(api.getTabChannelIds()).rejects.toThrow('no such table: settings')
  } finally {
    db.close()
  }
})
