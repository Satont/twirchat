import {
  cloneModerationButtons,
  DEFAULT_MODERATION_BUTTONS,
} from '@twirchat/shared/moderation-buttons'
import type { AppSettings } from '@twirchat/shared/types'
import { DEFAULT_SETTINGS } from '@twirchat/shared/types'

import { appSettingsSchema, partialAppSettingsSchema } from '../services/persisted-schemas'
import { getDb } from './db'
import { deepMerge } from './utils'

export const SettingsStore = {
  get(): AppSettings {
    const db = getDb()
    const row = db
      .query<{ value: string }, [string]>('SELECT value FROM settings WHERE key = ?')
      .get('app_settings')

    if (!row)
      return {
        ...DEFAULT_SETTINGS,
        overlay: { ...DEFAULT_SETTINGS.overlay },
        moderationButtons: cloneModerationButtons(DEFAULT_MODERATION_BUTTONS),
      }

    try {
      const parsed = partialAppSettingsSchema.parse(JSON.parse(row.value))
      const mentionAvatarStyle =
        parsed.mentionAvatarStyle ??
        (parsed.showMentionAvatar === false ? 'off' : DEFAULT_SETTINGS.mentionAvatarStyle)
      // Deep-merge with defaults so new fields added after the settings were saved
      // don't come back as undefined.
      return appSettingsSchema.parse({
        ...DEFAULT_SETTINGS,
        ...parsed,
        appFontSize: parsed.appFontSize ?? DEFAULT_SETTINGS.appFontSize,
        chatFontFamily: parsed.chatFontFamily ?? DEFAULT_SETTINGS.chatFontFamily,
        mentionAvatarStyle,
        showMentionAvatar: mentionAvatarStyle !== 'off',
        moderationButtons: cloneModerationButtons(
          parsed.moderationButtons ?? DEFAULT_MODERATION_BUTTONS,
        ),
        overlay: { ...DEFAULT_SETTINGS.overlay, ...parsed.overlay },
        hotkeys: { ...DEFAULT_SETTINGS.hotkeys, ...parsed.hotkeys },
        selfPing: parsed.selfPing
          ? { ...DEFAULT_SETTINGS.selfPing, ...parsed.selfPing }
          : DEFAULT_SETTINGS.selfPing,
        chatLayout: parsed.chatLayout
          ? { ...DEFAULT_SETTINGS.chatLayout, ...parsed.chatLayout }
          : DEFAULT_SETTINGS.chatLayout,
      })
    } catch {
      return {
        ...DEFAULT_SETTINGS,
        overlay: { ...DEFAULT_SETTINGS.overlay },
        moderationButtons: cloneModerationButtons(DEFAULT_MODERATION_BUTTONS),
      }
    }
  },

  set(settings: AppSettings): AppSettings {
    const mentionAvatarStyle =
      settings.mentionAvatarStyle ??
      (settings.showMentionAvatar === false ? 'off' : DEFAULT_SETTINGS.mentionAvatarStyle)
    const validated = appSettingsSchema.parse({
      ...settings,
      appFontSize: settings.appFontSize ?? DEFAULT_SETTINGS.appFontSize,
      chatFontFamily: settings.chatFontFamily ?? DEFAULT_SETTINGS.chatFontFamily,
      mentionAvatarStyle,
      showMentionAvatar: mentionAvatarStyle !== 'off',
      moderationButtons: cloneModerationButtons(
        settings.moderationButtons ?? DEFAULT_MODERATION_BUTTONS,
      ),
    })
    const db = getDb()
    db.run(
      'INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value',
      ['app_settings', JSON.stringify(validated)],
    )
    return validated
  },

  update(partial: Partial<AppSettings>): AppSettings {
    const merged = deepMerge(this.get(), partial)
    if (partial.mentionAvatarStyle === undefined && partial.showMentionAvatar !== undefined) {
      merged.mentionAvatarStyle = partial.showMentionAvatar
        ? merged.mentionAvatarStyle === 'off'
          ? DEFAULT_SETTINGS.mentionAvatarStyle
          : merged.mentionAvatarStyle
        : 'off'
    }
    return this.set(merged)
  },
}
