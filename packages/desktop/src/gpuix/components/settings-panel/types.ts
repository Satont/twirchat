import type { ModerationButtonConfig } from '@twirchat/shared/moderation-buttons'
import type {
  AppSettings,
  CustomPalette,
  HotkeySettings,
  SelfPingConfig,
} from '@twirchat/shared/types'
import type { ReactNode } from 'react'

import type { MessageKey } from '../../../i18n'
import type { SettingsSectionId } from '../../settings-search'
import type { PaletteInputs } from './general/ThemeSettings'

/** AppSettings with the optional selfPing and moderationButtons blocks materialized. */
export type EditableSettings = AppSettings & {
  selfPing: SelfPingConfig
  moderationButtons: ModerationButtonConfig[]
}

/** Sections that persist through the shared app-settings document. */
export type AppSettingsSectionId = Extract<
  SettingsSectionId,
  | 'appearance'
  | 'updates'
  | 'timestamps'
  | 'usernames'
  | 'replies'
  | 'twitch-chat-events'
  | 'self-ping'
  | 'overlay'
  | 'shortcuts'
  | 'twir-integration'
  | 'jeetbot-integration'
  | 'fossabot-integration'
  | 'nightbot-integration'
  | 'potat-integration'
  | 'supibot-integration'
  | 'moderation'
>

export interface HotkeyConfig {
  action: keyof HotkeySettings
  labelKey: MessageKey
  descriptionKey: MessageKey
}

export interface SettingsSectionsProps {
  local: EditableSettings
  patch: (mutate: (draft: EditableSettings) => void) => void
  appFooter: (section: AppSettingsSectionId) => ReactNode
  sliderWidth: number
  paletteInputs: PaletteInputs
  invalidPalette: boolean
  selectTheme: (value: AppSettings['theme']) => void
  selectThemeMode: (mode: AppSettings['themeMode']) => void
  editPalette: (key: keyof CustomPalette, value: string) => void
  resetPalette: () => void
  overlayUrl: string
  copyOverlayUrl: () => void
  appVersion: string
  checkingUpdates: boolean
  onCheckUpdates: () => void
  moderationResetKey: number
  onModerationInvalidChange: (invalid: boolean) => void
  recordingAction: keyof HotkeySettings | null
  setRecordingAction: (action: keyof HotkeySettings | null) => void
}
