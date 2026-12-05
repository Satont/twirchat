import type { Database } from 'bun:sqlite'
import { afterEach, describe, expect, test } from 'bun:test'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import {
  cloneModerationButtons,
  createModerationButton,
  DEFAULT_MODERATION_BUTTONS,
  formatModerationDuration,
  isModerationButtonSupportedOnPlatform,
  MAX_MODERATION_BUTTONS,
  type ModerationButtonConfig,
} from '@twirchat/shared/moderation-buttons'
import { DEFAULT_SETTINGS } from '@twirchat/shared/types'

import { moderationButtonTooltip, toChatModerationAction } from '../src/gpuix/moderation-buttons'
import { createModerationService } from '../src/services/moderation/service'
import type { TwitchBanRequest } from '../src/services/moderation/types'
import {
  appSettingsSchema,
  moderationButtonConfigSchema,
  partialAppSettingsSchema,
} from '../src/services/persisted-schemas'
import { initDb } from '../src/store/db'
import { SettingsStore } from '../src/store/settings-store'

describe('moderation buttons helpers', () => {
  test('formats durations into compact readable strings', () => {
    expect(formatModerationDuration(30)).toBe('30s')
    expect(formatModerationDuration(60)).toBe('1m')
    expect(formatModerationDuration(90)).toBe('1m 30s')
    expect(formatModerationDuration(300)).toBe('5m')
    expect(formatModerationDuration(600)).toBe('10m')
    expect(formatModerationDuration(3600)).toBe('1h')
    expect(formatModerationDuration(86_400)).toBe('1d')
    expect(formatModerationDuration(604_800)).toBe('1w')
  })

  test('checks platform support for warn and Kick timeout limits', () => {
    const warn = createModerationButton('warn', { id: 'w', reason: 'Keep it civil' })
    const shortTimeout = createModerationButton('timeout', {
      id: 't30',
      durationSeconds: 30,
      label: '30s',
    })
    const fiveMin = createModerationButton('timeout', {
      id: 't5m',
      durationSeconds: 300,
      label: '5m',
    })
    const twoWeeks = createModerationButton('timeout', {
      id: 't2w',
      durationSeconds: 1_209_600,
      label: '2w',
    })

    expect(isModerationButtonSupportedOnPlatform(warn, 'twitch')).toBe(true)
    expect(isModerationButtonSupportedOnPlatform(warn, 'kick')).toBe(false)
    expect(isModerationButtonSupportedOnPlatform(shortTimeout, 'twitch')).toBe(true)
    expect(isModerationButtonSupportedOnPlatform(shortTimeout, 'kick')).toBe(false)
    expect(isModerationButtonSupportedOnPlatform(fiveMin, 'twitch')).toBe(true)
    expect(isModerationButtonSupportedOnPlatform(fiveMin, 'kick')).toBe(true)
    expect(isModerationButtonSupportedOnPlatform(twoWeeks, 'twitch')).toBe(true)
    expect(isModerationButtonSupportedOnPlatform(twoWeeks, 'kick')).toBe(false)
  })

  test('maps button configurations to chat moderation actions and tooltips', () => {
    const timeout5m = createModerationButton('timeout', {
      id: 't5',
      durationSeconds: 300,
      label: '5m',
      reason: 'Spam',
    })
    const ban = createModerationButton('ban', { id: 'b', reason: 'Scam link' })
    const warn = createModerationButton('warn', { id: 'w', reason: 'No spoilers' })
    const del = createModerationButton('delete_message', { id: 'd' })
    const unban = createModerationButton('unban', { id: 'u' })

    expect(toChatModerationAction(timeout5m)).toEqual({
      action: 'timeout',
      durationSeconds: 300,
      label: 'Timeout 5m',
      reason: 'Spam',
    })
    expect(moderationButtonTooltip(timeout5m)).toBe('Timeout 5m — Spam')

    expect(toChatModerationAction(ban)).toEqual({
      action: 'ban',
      label: 'Ban permanently',
      reason: 'Scam link',
    })
    expect(moderationButtonTooltip(ban)).toBe('Ban permanently — Scam link')

    expect(toChatModerationAction(warn)).toEqual({
      action: 'warn',
      label: 'Warning issued.',
      reason: 'No spoilers',
    })
    expect(moderationButtonTooltip(warn)).toBe('Warn: No spoilers')

    expect(toChatModerationAction(del)).toEqual({
      action: 'delete_message',
      label: 'Delete message',
    })
    expect(toChatModerationAction(unban)).toEqual({
      action: 'unban',
      label: 'Unban / untimeout',
    })
  })
})

describe('moderation buttons schema validation', () => {
  test('accepts defaults and strips whitespace-only optional label/reason', () => {
    for (const button of DEFAULT_MODERATION_BUTTONS) {
      expect(moderationButtonConfigSchema.parse(button)).toEqual(button)
    }

    const parsed = moderationButtonConfigSchema.parse({
      id: 'custom-ban',
      action: 'ban',
      enabled: true,
      label: '   ',
      reason: '   ',
    })
    expect(cloneModerationButtons([parsed])).toEqual([
      {
        id: 'custom-ban',
        action: 'ban',
        enabled: true,
      },
    ])
  })

  test('rejects invalid durations, empty warn reasons, duplicate IDs, and over-limit lists', () => {
    expect(() =>
      moderationButtonConfigSchema.parse({
        id: 'bad-timeout',
        action: 'timeout',
        enabled: true,
        durationSeconds: 0,
      }),
    ).toThrow()

    expect(() =>
      moderationButtonConfigSchema.parse({
        id: 'bad-warn',
        action: 'warn',
        enabled: true,
        reason: '   ',
      }),
    ).toThrow()

    expect(() =>
      appSettingsSchema.parse({
        ...DEFAULT_SETTINGS,
        moderationButtons: [
          { id: 'dup', action: 'ban', enabled: true },
          { id: 'dup', action: 'delete_message', enabled: true },
        ],
      }),
    ).toThrow()

    const tooMany: ModerationButtonConfig[] = Array.from(
      { length: MAX_MODERATION_BUTTONS + 1 },
      (_, index) => ({
        id: `btn-${index}`,
        action: 'ban',
        enabled: true,
      }),
    )
    expect(() =>
      appSettingsSchema.parse({
        ...DEFAULT_SETTINGS,
        moderationButtons: tooMany,
      }),
    ).toThrow()
  })

  test('partialAppSettingsSchema falls back cleanly on corrupt moderationButtons', () => {
    const parsed = partialAppSettingsSchema.parse({
      moderationButtons: [{ id: 'broken', action: 'timeout', durationSeconds: -5 }],
    })
    expect(parsed.moderationButtons).toBeUndefined()
  })
})

describe('SettingsStore moderation buttons persistence', () => {
  let dir = ''
  let db: Database | null = null

  afterEach(() => {
    db?.close()
    db = null
    if (dir) rmSync(dir, { recursive: true, force: true })
    dir = ''
  })

  test('defaults for older profiles and round-trips custom configured buttons', () => {
    dir = mkdtempSync(join(tmpdir(), 'twirchat-mod-buttons-'))
    db = initDb(join(dir, 'twirchat.db'))

    const legacy = { ...DEFAULT_SETTINGS }
    delete legacy.showModerationButtons
    delete legacy.moderationButtons
    db.run('INSERT INTO settings (key, value) VALUES (?, ?)', [
      'app_settings',
      JSON.stringify(legacy),
    ])

    const loadedLegacy = SettingsStore.get()
    expect(loadedLegacy.showModerationButtons).toBe(true)
    expect(loadedLegacy.moderationButtons).toEqual(
      cloneModerationButtons(DEFAULT_MODERATION_BUTTONS),
    )

    const customButtons: ModerationButtonConfig[] = [
      { id: 'ban', action: 'ban', enabled: false },
      { id: 't-5m', action: 'timeout', durationSeconds: 300, label: '5m', enabled: true },
      {
        id: 't-10m',
        action: 'timeout',
        durationSeconds: 600,
        label: '10m',
        reason: 'Chill out',
        enabled: true,
      },
      { id: 'delete', action: 'delete_message', enabled: true },
    ]
    SettingsStore.set({
      ...loadedLegacy,
      showModerationButtons: false,
      moderationButtons: customButtons,
    })

    const reloaded = SettingsStore.get()
    expect(reloaded.showModerationButtons).toBe(false)
    expect(reloaded.moderationButtons).toEqual(customButtons)
  })
})

describe('moderation service reason forwarding', () => {
  test('forwards trimmed reason to Twitch banUser on timeout and ban', async () => {
    const requests: TwitchBanRequest[] = []
    const service = createModerationService({
      resolveTwitchBroadcasterUserId: async () => 'broadcaster-1',
      twitch: {
        banUser: async (_creds, _broadcaster, _mod, request) => {
          requests.push(request)
          return {
            platform: 'twitch',
            success: true,
            userId: request.user_id,
            isPermanent: request.duration === null,
            durationSeconds: request.duration ?? undefined,
            createdAt: new Date(),
          }
        },
        deleteMessage: async () => ({
          platform: 'twitch',
          success: true,
          messageId: 'm1',
        }),
        isModerator: async () => ({
          platform: 'twitch',
          userId: 'mod-1',
          isModerator: true,
        }),
      },
    })

    await service.execute({
      accessToken: 'tok',
      clientId: 'cid',
      platformUserId: 'mod-1',
      channelSlug: 'streamer',
      scopes: ['moderator:manage:banned_users'],
      action: 'timeout',
      targetUserId: 'user-9',
      durationSeconds: 300,
      reason: '  Spamming links  ',
    })

    expect(requests).toEqual([
      {
        user_id: 'user-9',
        duration: 300,
        reason: 'Spamming links',
      },
    ])
  })
})
