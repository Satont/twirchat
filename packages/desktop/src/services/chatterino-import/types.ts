import type { ModerationButtonConfig } from '@twirchat/shared/moderation-buttons'
import type {
  CustomPalette,
  HotkeySettings,
  Platform,
  SelfPingConfig,
  ThemeMode,
  ThemePreset,
  TimestampFormat,
  UsernameDisplayMode,
} from '@twirchat/shared/types'
import type { ModerationSettings } from '@twirchat/shared/user-profile'

import type { ChatPausePreferences } from '../chat-pause'
import type { CommunityBadgePreferences } from '../community-badges'
import type { ImageUploaderSettings } from '../image-uploader'
import type { MessageSimilaritySettings } from '../message-similarity'
import type { EmoteProvider } from '../provider-emotes'
import type { StreamerModeConfiguration } from '../streamer-mode'
import type { OutgoingTranslationMode, TranslationProvider } from '../translation'

export type ChatterinoClientKind =
  | 'chatterino'
  | 'chatterino7'
  | 'dankerino'
  | 'technorino'
  | 'leafyrino'
  | 'moltorino'
  | 'sloperino'
  | 'jilchat'
  | 'homies'
  | 'forserino'
  | 'featrino'
  | 'bluzyrino'
  | 'unknown'

export type ChatterinoImportCategory =
  | 'appearance'
  | 'moderation'
  | 'rules'
  | 'commands'
  | 'emotes'
  | 'notifications'
  | 'similarity'
  | 'pause'
  | 'streamer-mode'
  | 'logging'
  | 'image-uploader'
  | 'streamlink'
  | 'translation'
  | 'hotkeys'
  | 'channels'

export const CHATTERINO_IMPORT_CATEGORIES: readonly [
  ChatterinoImportCategory,
  ...ChatterinoImportCategory[],
] = [
  'appearance',
  'moderation',
  'rules',
  'commands',
  'emotes',
  'notifications',
  'similarity',
  'pause',
  'streamer-mode',
  'logging',
  'image-uploader',
  'streamlink',
  'translation',
  'hotkeys',
  'channels',
]

export type ChatterinoImportMode = 'merge' | 'replace'

export interface ChatterinoSourceFiles {
  settings: boolean
  commands: boolean
  windowLayout: boolean
}

export interface DetectedChatterinoSource {
  id: string
  path: string
  settingsDir: string
  clientKind: ChatterinoClientKind
  clientLabel: string
  files: ChatterinoSourceFiles
  modifiedAt: number | null
}

export interface ChatterinoImportPreviewCategory {
  id: ChatterinoImportCategory
  available: boolean
  itemCount: number
  details: string[]
  warnings: string[]
}

export interface ChatterinoImportPreview {
  sourcePath: string
  settingsDir: string
  sourceKind: 'directory' | 'bundle' | 'json'
  bundleFormat?: string
  clientKind: ChatterinoClientKind
  clientLabel: string
  files: ChatterinoSourceFiles
  categories: ChatterinoImportPreviewCategory[]
  warnings: string[]
}

export type ChatterinoImportSource =
  | { kind: 'path'; path: string }
  | { kind: 'json'; json: string; label?: string }

export interface ChatterinoImportRequest {
  source: ChatterinoImportSource
  categories: ChatterinoImportCategory[]
  mode: ChatterinoImportMode
}

export interface ImportedAppearancePatch {
  theme?: ThemePreset | 'custom'
  themeMode?: ThemeMode
  customPalette?: CustomPalette
  fontFamily?: string
  chatFontFamily?: string
  fontSize?: number
  showTimestamp?: boolean
  timestampFormat?: TimestampFormat
  usernameDisplayMode?: UsernameDisplayMode
  showMessageBorders?: boolean
  showTwitchJoinPart?: boolean
  showChatImagePreviews?: boolean
  showBadges?: boolean
  potatIntegrationEnabled?: boolean
  supibotIntegrationEnabled?: boolean
}

export interface ImportedModerationData {
  inlineButtons?: ModerationButtonConfig[]
  showInlineButtons?: boolean
  userCardSettings?: Partial<ModerationSettings>
  customCommandButtons: ImportedCommandItem[]
}

export interface ImportedHighlightItem {
  id: string
  name?: string
  target: 'message' | 'user' | 'badge' | 'filter'
  pattern: string
  enabled: boolean
  regex: boolean
  caseSensitive: boolean
  wholeWord: boolean
  color: string
  mentions: boolean
  sound: boolean
  flash: boolean
}

export interface ImportedIgnoreItem {
  id: string
  target: 'message' | 'user'
  pattern: string
  enabled: boolean
  regex: boolean
  caseSensitive: boolean
  wholeWord: boolean
  placeholder: boolean
  replacement?: string
  action: 'hide' | 'replace' | 'suppress-highlights'
}

export interface ImportedFilterItem {
  id: string
  sourceId?: string
  name: string
  expression: string
}

export interface ImportedRulesData {
  highlights: ImportedHighlightItem[]
  ignores: ImportedIgnoreItem[]
  filters: ImportedFilterItem[]
  highlightOwnMessages?: boolean
  highlightReplies?: boolean
  providerHighlights?: boolean
  filterOwnMessages?: boolean
  selfPing?: Partial<SelfPingConfig>
}

export interface ImportedCommandItem {
  id: string
  name: string
  template: string
  showInMessageMenu: boolean
}

export interface ImportedEmotesData {
  enabled?: Partial<Record<EmoteProvider, boolean>>
  zeroWidth?: boolean
  modifiers?: boolean
  badges?: boolean
  paints?: boolean
  communityBadges?: Partial<CommunityBadgePreferences>
  personal?: boolean
  sendPresence?: boolean
  emojiCompletion?: boolean
}

export interface ImportedNotificationsData {
  soundEnabled?: boolean
  desktopEnabled?: boolean
  soundPath?: string
  backgroundOnly?: boolean
  mutedChannels: string[]
}

export interface ImportedLoggingData {
  enabled?: boolean
  directory?: string
  onlyLogListedChannels?: boolean
  channels: { platform: Platform; channelId: string }[]
  twitchHistoryEnabled?: boolean
}

export interface ImportedStreamlinkData {
  executable: string
  arguments: string[]
}

export interface ImportedTranslationChannel {
  platform: Platform
  channelId: string
  incoming?: boolean
  outgoingMode?: OutgoingTranslationMode
  targetLanguage?: string
}

export interface ImportedTranslationData {
  provider?: TranslationProvider
  targetLanguage?: string
  outgoingMode?: OutgoingTranslationMode
  libreEndpoint?: string
  azureEndpoint?: string
  azureRegion?: string
  channels: ImportedTranslationChannel[]
}

export interface ImportedHotkeyItem {
  id: string
  name: string
  enabled: boolean
  category: 'window' | 'split' | 'splitInput' | 'popupWindow'
  action: string
  keys: string[]
  arguments: string[]
}

export interface ImportedHotkeysData {
  bindings: ImportedHotkeyItem[]
  legacyHotkeys: Partial<HotkeySettings>
}

export interface ImportedChannelRef {
  platform: 'twitch' | 'kick' | 'youtube'
  channelSlug: string
  displayName: string
}

export type ImportedSplitNode =
  | {
      type: 'split'
      direction: 'horizontal' | 'vertical'
      flex: number
      children: ImportedSplitNode[]
    }
  | {
      type: 'panel'
      flex: number
      kind: 'channel'
      channel: ImportedChannelRef
      filterSourceIds: string[]
    }
  | {
      type: 'panel'
      flex: number
      kind: 'feed'
      channels: ImportedChannelRef[]
      filterSourceIds: string[]
    }

export interface ImportedTabItem {
  title?: string
  color?: string
  selected: boolean
  root: ImportedSplitNode
}

export interface ImportedChannelsData {
  channels: ImportedChannelRef[]
  tabs: ImportedTabItem[]
}

export interface ParsedChatterinoProfile {
  sourcePath: string
  settingsDir: string
  clientKind: ChatterinoClientKind
  clientLabel: string
  files: ChatterinoSourceFiles
  preview: ChatterinoImportPreview
  appearance?: ImportedAppearancePatch
  moderation?: ImportedModerationData
  rules?: ImportedRulesData
  commands?: ImportedCommandItem[]
  emotes?: ImportedEmotesData
  notifications?: ImportedNotificationsData
  similarity?: Partial<MessageSimilaritySettings>
  pause?: Partial<ChatPausePreferences>
  streamerMode?: Partial<StreamerModeConfiguration>
  logging?: ImportedLoggingData
  imageUploader?: Partial<ImageUploaderSettings>
  streamlink?: ImportedStreamlinkData
  translation?: ImportedTranslationData
  hotkeys?: ImportedHotkeysData
  channels?: ImportedChannelsData
}

export interface ResolvedImportedTab {
  tabId: string
  title?: string
  color?: string
  primaryChannelId?: string
  selected: boolean
  paneFilterMap: Record<string, string[]>
}

export interface ChatterinoPresentationImportPayload {
  mode: ChatterinoImportMode
  rules?: ImportedRulesData
  commands?: ImportedCommandItem[]
  notifications?: ImportedNotificationsData
  hotkeys?: ImportedHotkeysData
  tabs?: ResolvedImportedTab[]
  replaceTabs?: boolean
}

export interface ChatterinoBackendImportResult {
  clientKind: ChatterinoClientKind
  clientLabel: string
  importedCategories: ChatterinoImportCategory[]
  counts: Partial<Record<ChatterinoImportCategory, number>>
  warnings: string[]
  presentation: ChatterinoPresentationImportPayload
}

export interface ChatterinoImportResult {
  clientKind: ChatterinoClientKind
  clientLabel: string
  importedCategories: ChatterinoImportCategory[]
  counts: Partial<Record<ChatterinoImportCategory, number>>
  warnings: string[]
}
