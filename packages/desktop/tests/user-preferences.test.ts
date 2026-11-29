import type { Database } from 'bun:sqlite'
import { afterEach, beforeEach, describe, expect, test } from 'bun:test'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import {
  DEFAULT_MODERATION_SETTINGS,
  validateModerationSettings,
} from '@twirchat/shared/user-profile'

import { BackendConnection } from '../src/backend-connection'
import { ChatAggregator } from '../src/chat/aggregator'
import { createDesktopApi } from '../src/gpuix/backend/api'
import { createDesktopEvents } from '../src/gpuix/backend/events'
import { initDb } from '../src/store/db'
import { WatchedChannelManager } from '../src/watched-channels/manager'
import { literal, required } from './fixture-values'
const api = createDesktopApi({
  aggregator: new ChatAggregator(),
  backendConn: new BackendConnection('user-preferences-test'),
  currentStatuses: new Map(),
  events: createDesktopEvents(),
  watchedChannelManager: new WatchedChannelManager(),
  openBrowser() {
    throw new Error('Preferences do not open a browser.')
  },
})
let directory: string
let db: Database
beforeEach(() => {
  directory = mkdtempSync(join(tmpdir(), 'twirchat-user-notes-'))
  db = initDb(join(directory, 'notes.sqlite'))
})
afterEach(() => {
  db.close()
  rmSync(directory, { recursive: true, force: true })
})
describe('local user notes and moderation settings', () => {
  test('notes survive reopening and remain isolated by platform and numeric ID', async () => {
    const target = { platform: literal('twitch'), platformUserId: '123' }
    expect(await api.getUserNotes(target)).toBe('')
    await api.setUserNotes({
      ...target,
      text: '# Note\nПривет **world**\n<script>literal</script>',
    })
    db.close()
    db = initDb(join(directory, 'notes.sqlite'))
    expect(await api.getUserNotes(target)).toBe(
      '# Note\nПривет **world**\n<script>literal</script>',
    )
    expect(await api.getUserNotes({ ...target, platform: 'kick' })).toBe('')
    expect(await api.getUserNotes({ ...target, platformUserId: '124' })).toBe('')
    await api.setUserNotes({ ...target, text: '' })
    expect(await api.getUserNotes(target)).toBe('')
  })
  test('oversized or invalid notes cannot overwrite saved notes', async () => {
    const target = { platform: literal('twitch'), platformUserId: '123' }
    await api.setUserNotes({ ...target, text: 'keep' })
    await expect(api.setUserNotes({ ...target, text: 'a'.repeat(50001) })).rejects.toThrow()
    await expect(api.setUserNotes({ ...target, platformUserId: '', text: 'bad' })).rejects.toThrow()
    expect(await api.getUserNotes(target)).toBe('keep')
  })
  test('eight customized durations and reasons persist, invalid edits retain last settings', async () => {
    const defaults = await api.getModerationSettings()
    expect(defaults).toEqual(DEFAULT_MODERATION_SETTINGS)
    defaults.timeouts[0] = { label: 'Quick', seconds: 7 }
    defaults.reasons = ['Custom reason']
    defaults.defaultReason = 'Custom reason'
    await api.saveModerationSettings(defaults)
    expect(await api.getModerationSettings()).toEqual(defaults)
    await expect(api.saveModerationSettings({ ...defaults, timeouts: [] })).rejects.toThrow('eight')
    expect(await api.getModerationSettings()).toEqual(defaults)
    expect(required(DEFAULT_MODERATION_SETTINGS.timeouts[0]).seconds).toBe(1)
  })
  test.each([0, -1, 1209601, 1.5, NaN])('rejects invalid timeout seconds %s', (seconds) => {
    const input = structuredClone(DEFAULT_MODERATION_SETTINGS)
    required(input.timeouts[0]).seconds = seconds
    expect(() => validateModerationSettings(input)).toThrow()
  })
})
