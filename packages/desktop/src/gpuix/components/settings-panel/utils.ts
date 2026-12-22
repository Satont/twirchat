import {
  cloneModerationButtons,
  DEFAULT_MODERATION_BUTTONS,
} from '@twirchat/shared/moderation-buttons'
import { DEFAULT_SETTINGS } from '@twirchat/shared/types'
import type { AppSettings } from '@twirchat/shared/types'

import type { AppSettingsSectionId, EditableSettings } from './types'

const DEFAULT_SELF_PING = DEFAULT_SETTINGS.selfPing ?? {
  enabled: false,
  color: 'rgba(239, 68, 68, 0.2)',
}

export function makeLocal(settings: AppSettings): EditableSettings {
  return {
    ...settings,
    overlay: { ...settings.overlay },
    selfPing: { ...(settings.selfPing ?? DEFAULT_SELF_PING) },
    hotkeys: { ...(settings.hotkeys ?? DEFAULT_SETTINGS.hotkeys) },
    moderationButtons: cloneModerationButtons(
      settings.moderationButtons ?? DEFAULT_MODERATION_BUTTONS,
    ),
  }
}

export const APP_SETTINGS_SECTIONS: readonly AppSettingsSectionId[] = [
  'appearance',
  'updates',
  'timestamps',
  'usernames',
  'replies',
  'twitch-chat-events',
  'self-ping',
  'overlay',
  'shortcuts',
  'twir-integration',
  'jeetbot-integration',
  'fossabot-integration',
  'nightbot-integration',
  'potat-integration',
  'supibot-integration',
  'moderation',
]

export function appSectionFields(
  section: AppSettingsSectionId,
  source: EditableSettings,
): Partial<EditableSettings> {
  switch (section) {
    case 'appearance':
      return {
        language: source.language,
        theme: source.theme,
        themeMode: source.themeMode,
        customPalette: source.customPalette,
        fontFamily: source.fontFamily,
        appFontSize: source.appFontSize,
        chatFontFamily: source.chatFontFamily,
        tabStyle: source.tabStyle,
        extendWrappedTabs: source.extendWrappedTabs,
        showObsRemoteButton: source.showObsRemoteButton,
      }
    case 'updates':
      return { autoCheckUpdates: source.autoCheckUpdates }
    case 'timestamps':
      return {
        showTimestamp: source.showTimestamp,
        timestampFormat: source.timestampFormat,
      }
    case 'usernames':
      return { usernameDisplayMode: source.usernameDisplayMode }
    case 'replies':
      return { replyOnDoubleClick: source.replyOnDoubleClick }
    case 'twitch-chat-events':
      return { showTwitchJoinPart: source.showTwitchJoinPart }
    case 'self-ping':
      return { selfPing: { ...source.selfPing } }
    case 'overlay':
      return { overlay: { ...source.overlay } }
    case 'shortcuts':
      return { hotkeys: { ...source.hotkeys } }
    case 'twir-integration':
      return {
        twirIntegrationEnabled: source.twirIntegrationEnabled,
        twirNowPlayingEnabled: source.twirNowPlayingEnabled,
      }
    case 'jeetbot-integration':
      return { jeetbotIntegrationEnabled: source.jeetbotIntegrationEnabled }
    case 'fossabot-integration':
      return { fossabotIntegrationEnabled: source.fossabotIntegrationEnabled }
    case 'nightbot-integration':
      return { nightbotIntegrationEnabled: source.nightbotIntegrationEnabled }
    case 'potat-integration':
      return { potatIntegrationEnabled: source.potatIntegrationEnabled }
    case 'supibot-integration':
      return { supibotIntegrationEnabled: source.supibotIntegrationEnabled }
    case 'moderation':
      return {
        showModerationRail: source.showModerationRail,
        showModerationButtons: source.showModerationButtons,
        moderationButtons: source.moderationButtons,
      }
    default:
      return {}
  }
}

export function appSectionDirty(
  section: AppSettingsSectionId,
  local: EditableSettings,
  persisted: EditableSettings,
): boolean {
  return (
    JSON.stringify(appSectionFields(section, local)) !==
    JSON.stringify(appSectionFields(section, persisted))
  )
}
