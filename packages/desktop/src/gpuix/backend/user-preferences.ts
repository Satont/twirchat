import type { Platform } from '@twirchat/shared/types'
import {
  DEFAULT_MODERATION_SETTINGS,
  validateModerationSettings,
  type ModerationSettings,
} from '@twirchat/shared/user-profile'

import { readSettingValue, writeSettingValue } from '../../store/settings-kv'

const MODERATION_SETTINGS_KEY = 'gpuix_ui_moderation_settings_v1'

function noteKey(params: { platform: Platform; platformUserId: string }): string {
  if (
    !['twitch', 'youtube', 'kick', 'vkplay'].includes(params.platform) ||
    !params.platformUserId ||
    params.platformUserId.length > 256
  )
    throw new Error('A valid platform and user ID are required.')
  return `gpuix_ui_user_notes_${params.platform}_${params.platformUserId}`
}
async function getUserNotes(params: {
  platform: Platform
  platformUserId: string
}): Promise<string> {
  return readSettingValue(noteKey(params)) ?? ''
}
async function setUserNotes(params: {
  platform: Platform
  platformUserId: string
  text: string
}): Promise<void> {
  if (typeof params.text !== 'string' || params.text.length > 50000)
    throw new Error('Notes may contain at most 50000 characters.')
  writeSettingValue({ key: noteKey(params), value: params.text })
}
async function getModerationSettings(): Promise<ModerationSettings> {
  const value = readSettingValue(MODERATION_SETTINGS_KEY)
  return value === null
    ? structuredClone(DEFAULT_MODERATION_SETTINGS)
    : validateModerationSettings(JSON.parse(value))
}
async function saveModerationSettings(settings: ModerationSettings): Promise<void> {
  writeSettingValue({
    key: MODERATION_SETTINGS_KEY,
    value: JSON.stringify(validateModerationSettings(settings)),
  })
}

export const userPreferencesApi = {
  getUserNotes,
  setUserNotes,
  getModerationSettings,
  saveModerationSettings,
}

export type UserPreferencesApi = typeof userPreferencesApi
