import { isAbsolute } from 'node:path'

import type {
  HotkeySettings,
  Platform,
  SelfPingConfig,
  TimestampFormat,
  UsernameDisplayMode,
} from '@twirchat/shared/types'

import type { ChatPausePreferences } from '../chat/pause'
import type { CommunityBadgePreferences } from '../community-badges'
import type { ImageUploaderSettings } from '../image-uploader'
import type { MessageSimilaritySettings } from '../message-similarity'
import type { EmoteProvider } from '../provider-emotes'
import type {
  StreamerMode,
  StreamerModeConfiguration,
  StreamerModeSettings,
} from '../streamer-mode'
import type { OutgoingTranslationMode, TranslationProvider } from '../translation'
import {
  convertQtColorToCssHex,
  convertQtColorToOpaqueHex,
  convertQtColorToRgba,
  DEFAULT_HIGHLIGHT_HEX,
  mapChatterinoThemeName,
  parseChatterinoThemeJson,
} from './colors'
import { parseChatterinoModeration } from './moderation'
import type {
  ChatterinoClientKind,
  ChatterinoImportCategory,
  ChatterinoImportPreviewCategory,
  ChatterinoSourceFiles,
  ImportedAppearancePatch,
  ImportedChannelRef,
  ImportedChannelsData,
  ImportedCommandItem,
  ImportedEmotesData,
  ImportedFilterItem,
  ImportedHighlightItem,
  ImportedHotkeyItem,
  ImportedHotkeysData,
  ImportedIgnoreItem,
  ImportedLoggingData,
  ImportedNotificationsData,
  ImportedRulesData,
  ImportedSplitNode,
  ImportedStreamlinkData,
  ImportedTabItem,
  ImportedTranslationChannel,
  ImportedTranslationData,
  ParsedChatterinoProfile,
} from './types'

const CLIENT_LABELS: Record<ChatterinoClientKind, string> = {
  chatterino: 'Chatterino 2',
  chatterino7: 'Chatterino7',
  dankerino: 'Dankerino',
  technorino: 'Technorino',
  leafyrino: 'Leafyrino',
  moltorino: 'Moltorino',
  sloperino: 'Sloperino',
  jilchat: 'Jilchat',
  homies: 'Chatterino Homies',
  forserino: 'Forserino',
  featrino: 'Featrino',
  bluzyrino: 'Bluzyrino',
  unknown: 'Chatterino-compatible',
}

const LOCAL_RESERVED_COMMANDS = new Set([
  'user',
  'search',
  'mentions',
  'pause',
  'resume',
  'copy',
  'clearmessages',
])

const HOTKEY_CATEGORY_MAP: Record<string, ImportedHotkeyItem['category']> = {
  window: 'window',
  split: 'split',
  splitinput: 'splitInput',
  popupwindow: 'popupWindow',
}

const STREAMLINK_QUALITY_MAP: Record<string, string> = {
  source: 'best',
  best: 'best',
  high: '720p60,720p,best',
  medium: '480p,best',
  low: '360p,worst',
  audioonly: 'audio_only',
  'audio only': 'audio_only',
  choose: 'best',
}

const QT_KEY_ALIASES: Record<string, string> = {
  control: 'ctrl',
  ctrl: 'ctrl',
  meta: 'cmd',
  command: 'cmd',
  super: 'cmd',
  alt: 'alt',
  option: 'alt',
  shift: 'shift',
  return: 'enter',
  enter: 'enter',
  esc: 'escape',
  escape: 'escape',
  pgup: 'pageup',
  pgdown: 'pagedown',
  del: 'delete',
  ins: 'insert',
  backtab: 'tab',
  left: 'left',
  right: 'right',
  up: 'up',
  down: 'down',
  space: 'space',
  '+': 'plus',
}

const MODIFIER_ORDER = ['ctrl', 'cmd', 'alt', 'shift']

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value)
}

function getPath(root: unknown, segments: readonly string[]): unknown {
  let current: unknown = root
  for (const segment of segments) {
    if (!isRecord(current)) return undefined
    current = current[segment]
  }
  return current
}

function getBool(root: unknown, segments: readonly string[]): boolean | undefined {
  const value = getPath(root, segments)
  return typeof value === 'boolean' ? value : undefined
}

function getNumber(root: unknown, segments: readonly string[]): number | undefined {
  const value = getPath(root, segments)
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined
}

function getString(root: unknown, segments: readonly string[]): string | undefined {
  const value = getPath(root, segments)
  return typeof value === 'string' ? value : undefined
}

function getArray(root: unknown, segments: readonly string[]): unknown[] | undefined {
  const value = getPath(root, segments)
  return Array.isArray(value) ? value : undefined
}

function hasPath(root: unknown, segments: readonly string[]): boolean {
  return getPath(root, segments) !== undefined
}

function hasControlChar(value: string): boolean {
  for (let index = 0; index < value.length; index++) {
    const code = value.charCodeAt(index)
    if (code < 0x20 || code === 0x7f) return true
  }
  return false
}

export function detectChatterinoClientKind(
  settingsJson: unknown,
  sourcePath = '',
): { kind: ChatterinoClientKind; label: string } {
  const lowerPath = sourcePath.toLowerCase()

  if (
    hasPath(settingsJson, ['appearance', 'badges', 'jiltv']) ||
    hasPath(settingsJson, ['appearance', 'badges', '7overlay']) ||
    hasPath(settingsJson, ['appearance', 'badges', 'bchat']) ||
    hasPath(settingsJson, ['appearance', 'channelNamePaints']) ||
    hasPath(settingsJson, ['appearance', 'animateAllTabPaints'])
  ) {
    return { kind: 'jilchat', label: CLIENT_LABELS.jilchat }
  }

  if (hasPath(settingsJson, ['appearance', 'badges', 'sloperino'])) {
    return { kind: 'sloperino', label: CLIENT_LABELS.sloperino }
  }

  if (
    hasPath(settingsJson, ['leafyrino']) ||
    hasPath(settingsJson, ['appearance', 'splits', 'showMps']) ||
    hasPath(settingsJson, ['appearance', 'badges', 'folhinha']) ||
    hasPath(settingsJson, ['appearance', 'badges', 'chatsen'])
  ) {
    return { kind: 'leafyrino', label: CLIENT_LABELS.leafyrino }
  }

  if (
    hasPath(settingsJson, ['moltorino']) ||
    hasPath(settingsJson, ['appearance', 'badges', 'moltorino']) ||
    hasPath(settingsJson, ['appearance', 'badges', 'bluzyrino'])
  ) {
    return { kind: 'moltorino', label: CLIENT_LABELS.moltorino }
  }

  if (hasPath(settingsJson, ['behaviour', 'rainbow'])) {
    return { kind: 'forserino', label: CLIENT_LABELS.forserino }
  }

  if (
    typeof getPath(settingsJson, ['appearance', 'badges', 'homies']) === 'boolean' ||
    hasPath(settingsJson, ['emotes', 'homies'])
  ) {
    return { kind: 'homies', label: CLIENT_LABELS.homies }
  }

  if (
    hasPath(settingsJson, ['external', 'streamlink', 'optionsAds']) ||
    hasPath(settingsJson, ['external', 'streamlink', 'optionsLatency'])
  ) {
    return { kind: 'featrino', label: CLIENT_LABELS.featrino }
  }

  if (
    hasPath(settingsJson, ['misc', 'clientDetectionIcon']) ||
    hasPath(settingsJson, ['misc', 'displaySevenTVPaints']) ||
    hasPath(settingsJson, ['misc', 'displaySevenTVAnimatedProfile'])
  ) {
    return { kind: 'technorino', label: CLIENT_LABELS.technorino }
  }

  if (
    hasPath(settingsJson, ['misc', 'dankerinoAlwaysAskUpload']) ||
    hasPath(settingsJson, ['misc', 'dankerinoThreeLetterApiEasterEgg']) ||
    hasPath(settingsJson, ['misc', 'nonceFuckeryEnabled']) ||
    hasPath(settingsJson, ['appearance', 'messages', 'gratOutRecents'])
  ) {
    return { kind: 'dankerino', label: CLIENT_LABELS.dankerino }
  }

  if (
    hasPath(settingsJson, ['emotes', 'seventv', 'personal']) ||
    hasPath(settingsJson, ['x-chatterino7'])
  ) {
    return { kind: 'chatterino7', label: CLIENT_LABELS.chatterino7 }
  }

  if (lowerPath.includes('bluzyrino')) {
    return { kind: 'bluzyrino', label: CLIENT_LABELS.bluzyrino }
  }

  if (
    isRecord(settingsJson) &&
    [
      'appearance',
      'behaviour',
      'highlighting',
      'moderation',
      'emotes',
      'filtering',
      'similarity',
      'streamerMode',
      'logging',
      'timeouts',
    ].some((key) => key in settingsJson)
  ) {
    return { kind: 'chatterino', label: CLIENT_LABELS.chatterino }
  }

  return { kind: 'unknown', label: CLIENT_LABELS.unknown }
}

function mapTimestampFormat(raw: string): TimestampFormat {
  const value = raw.trim()
  const hasMeridiem = /(?:^|[^a-z])(?:a|ap)(?:[^a-z]|$)/iu.test(value)
  const hasMillis = /z/iu.test(value)
  const hasSeconds = /s/u.test(value)
  if (hasMeridiem) {
    return hasSeconds ? 'hh:MM:SS A' : 'hh:MM A'
  }
  if (hasMillis) return 'HH:MM:SS.sss'
  if (hasSeconds) return 'HH:MM:SS'
  return 'HH:MM'
}

function mapUsernameDisplayMode(raw: number): UsernameDisplayMode | undefined {
  if (raw === 1) return 'username'
  if (raw === 2) return 'localized'
  if (raw === 3) return 'localized-and-username'
  return undefined
}

function convertSoundPath(raw: string | undefined): string | undefined {
  if (typeof raw !== 'string') return undefined
  const trimmed = raw.trim()
  if (!trimmed || trimmed.startsWith('qrc:')) return undefined
  if (trimmed.startsWith('file://')) {
    try {
      const parsed = new URL(trimmed)
      let pathname = decodeURIComponent(parsed.pathname)
      if (/^\/[A-Za-z]:\//u.test(pathname)) pathname = pathname.slice(1)
      return pathname
    } catch {
      return undefined
    }
  }
  return trimmed.slice(0, 4096)
}

function decodeQtKeyboardModifier(raw: number): string {
  if (!Number.isFinite(raw) || raw <= 0) return 'none'
  const keys: string[] = []
  if ((raw & 0x04000000) !== 0) keys.push('ctrl')
  if ((raw & 0x08000000) !== 0) keys.push('alt')
  if ((raw & 0x02000000) !== 0) keys.push('shift')
  if ((raw & 0x10000000) !== 0) keys.push('cmd')
  return keys.length > 0 ? keys.join('+') : 'none'
}

function normalizeQtChord(rawChord: string): string | null {
  let input = rawChord.trim().toLowerCase()
  if (!input) return null
  if (input === '+') input = 'plus'
  else if (input.endsWith('++')) input = `${input.slice(0, -1)}plus`
  const rawParts = input
    .split('+')
    .map((part) => part.trim())
    .filter(Boolean)
  if (rawParts.length === 0) return null

  const normalizedParts: string[] = []
  let hadBacktab = false
  for (const part of rawParts) {
    if (part === 'backtab') hadBacktab = true
    normalizedParts.push(QT_KEY_ALIASES[part] ?? part)
  }
  if (hadBacktab && !normalizedParts.includes('shift')) {
    normalizedParts.push('shift')
  }

  const uniqueParts = [...new Set(normalizedParts)]
  const nonModifiers = uniqueParts.filter((part) => !MODIFIER_ORDER.includes(part))
  if (nonModifiers.length !== 1) return null
  const mainKey = nonModifiers[0]
  if (!mainKey || /[\s\r\n]/u.test(mainKey)) return null
  const mods = MODIFIER_ORDER.filter((mod) => uniqueParts.includes(mod))
  return [...mods, mainKey].join('+')
}

function parseQtKeySequence(raw: string): string[] | null {
  const chords = raw
    .split(',')
    .map((part) => normalizeQtChord(part))
    .filter((chord): chord is string => chord !== null)
  if (chords.length === 0 || chords.length > 4) return null
  return chords
}

function splitShellArgs(raw: string): string[] {
  const args: string[] = []
  let current = ''
  let quote: '"' | "'" | null = null
  for (let index = 0; index < raw.length; index++) {
    const char = raw[index]
    if (!char) continue
    if (quote) {
      if (char === '\\' && quote === '"' && index + 1 < raw.length) {
        current += raw[++index] ?? ''
      } else if (char === quote) {
        quote = null
      } else {
        current += char
      }
    } else if (char === '"' || char === "'") {
      quote = char
    } else if (/\s/u.test(char)) {
      if (current) {
        args.push(current)
        current = ''
      }
    } else {
      current += char
    }
  }
  if (current) args.push(current)
  return args
}

function parseAppearance(
  settingsJson: unknown,
  customThemeJson: unknown,
): { data?: ImportedAppearancePatch; details: string[]; warnings: string[]; itemCount: number } {
  const patch: ImportedAppearancePatch = {}
  const details: string[] = []
  const warnings: string[] = []

  const customTheme = parseChatterinoThemeJson(customThemeJson)
  const themeName = getString(settingsJson, ['appearance', 'theme', 'name'])
  if (customTheme) {
    patch.theme = 'custom'
    patch.themeMode = customTheme.themeMode
    patch.customPalette = customTheme.palette
    details.push(`custom theme (${themeName ?? 'imported'})`)
  } else {
    const mappedTheme = mapChatterinoThemeName(themeName)
    if (mappedTheme) {
      patch.theme = mappedTheme.theme
      patch.themeMode = mappedTheme.themeMode
      details.push(`theme: ${themeName}`)
    }
  }

  const fontFamily = getString(settingsJson, ['appearance', 'currentFontFamily'])?.trim()
  if (fontFamily && fontFamily.length <= 120 && !hasControlChar(fontFamily)) {
    patch.chatFontFamily = fontFamily
    details.push(`chat font: ${fontFamily}`)
  }

  const fontSizePt = getNumber(settingsJson, ['appearance', 'currentFontSize'])
  if (fontSizePt !== undefined && fontSizePt >= 6 && fontSizePt <= 36) {
    const px = Math.max(11, Math.min(24, Math.round((fontSizePt * 4) / 3)))
    patch.fontSize = px
    details.push(`font size: ${px}px`)
  }

  const showTimestamp = getBool(settingsJson, ['appearance', 'messages', 'showTimestamps'])
  if (showTimestamp !== undefined) {
    patch.showTimestamp = showTimestamp
  }

  const timestampFormatRaw = getString(settingsJson, ['appearance', 'messages', 'timestampFormat'])
  if (timestampFormatRaw) {
    patch.timestampFormat = mapTimestampFormat(timestampFormatRaw)
    details.push(`timestamps: ${patch.timestampFormat}`)
  }

  const usernameModeRaw = getNumber(settingsJson, ['appearance', 'messages', 'usernameDisplayMode'])
  if (usernameModeRaw !== undefined) {
    const mapped = mapUsernameDisplayMode(usernameModeRaw)
    if (mapped) {
      patch.usernameDisplayMode = mapped
      details.push(`usernames: ${mapped}`)
    }
  }

  const separateMessages = getBool(settingsJson, ['appearance', 'messages', 'separateMessages'])
  if (separateMessages !== undefined) {
    patch.showMessageBorders = separateMessages
  }

  const showJoins = getBool(settingsJson, ['behaviour', 'showJoins'])
  const showParts = getBool(settingsJson, ['behaviour', 'showParts'])
  if (showJoins !== undefined || showParts !== undefined) {
    patch.showTwitchJoinPart = Boolean(showJoins || showParts)
  }

  const thumbnailSize = getNumber(settingsJson, ['appearance', 'thumbnailSize'])
  if (thumbnailSize !== undefined) {
    patch.showChatImagePreviews = thumbnailSize > 0
  }

  const potatEnabled = getBool(settingsJson, ['moltorino', 'includePotatCommands'])
  if (potatEnabled !== undefined) {
    patch.potatIntegrationEnabled = potatEnabled
  }

  const supibotEnabled = getBool(settingsJson, ['leafyrino', 'includeSupibotCommands'])
  if (supibotEnabled !== undefined) {
    patch.supibotIntegrationEnabled = supibotEnabled
  }

  const itemCount = Object.keys(patch).length
  if (itemCount === 0) return { details, warnings, itemCount: 0 }
  return { data: patch, details, warnings, itemCount }
}

function parseRules(settingsJson: unknown): {
  data?: ImportedRulesData
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const highlights: ImportedHighlightItem[] = []
  const ignores: ImportedIgnoreItem[] = []
  const filters: ImportedFilterItem[] = []
  const warnings: string[] = []
  const details: string[] = []

  let highlightOwnMessages: boolean | undefined
  let highlightReplies: boolean | undefined
  let providerHighlights: boolean | undefined
  let filterOwnMessages: boolean | undefined
  let selfPing: Partial<SelfPingConfig> | undefined

  const seenIds = new Set<string>()
  const uniqueId = (prefix: string, candidate?: string): string => {
    const cleaned = candidate?.trim().replace(/[^a-zA-Z0-9_-]+/gu, '-')
    let base = cleaned ? `${prefix}-${cleaned}`.slice(0, 64) : prefix
    if (!seenIds.has(base)) {
      seenIds.add(base)
      return base
    }
    let counter = 2
    while (seenIds.has(`${base}-${counter}`)) counter++
    base = `${base}-${counter}`
    seenIds.add(base)
    return base
  }

  // 1. Modern Chatterino2/Dankerino/Technorino v2 highlights (`/highlighting/highlights2`).
  const highlights2 = getArray(settingsJson, ['highlighting', 'highlights2'])
  if (highlights2 && highlights2.length > 0) {
    for (let index = 0; index < highlights2.length; index++) {
      const entry = highlights2[index]
      if (!isRecord(entry)) continue
      const id = typeof entry.id === 'string' ? entry.id : ''
      const type = typeof entry.type === 'string' ? entry.type : ''
      const enabled = typeof entry.enabled === 'boolean' ? entry.enabled : true
      const name =
        typeof entry.name === 'string' && entry.name.trim()
          ? entry.name.trim().slice(0, 100)
          : undefined
      const mentions = typeof entry.showInMentions === 'boolean' ? entry.showInMentions : false
      const flash = typeof entry.alert === 'boolean' ? entry.alert : false
      const sound = typeof entry.sound === 'string' ? entry.sound.length > 0 : false
      const color =
        convertQtColorToCssHex(
          typeof entry.backgroundColor === 'string' ? entry.backgroundColor : undefined,
          DEFAULT_HIGHLIGHT_HEX,
        ) ?? DEFAULT_HIGHLIGHT_HEX

      if (id === 'yourusername') {
        const rgba = convertQtColorToRgba(
          typeof entry.backgroundColor === 'string' ? entry.backgroundColor : undefined,
        )
        selfPing = { enabled, ...(rgba ? { color: rgba } : {}) }
        continue
      }
      if (id === 'yourmessages') {
        highlightOwnMessages = enabled
        continue
      }
      if (id === 'subscribedthread') {
        highlightReplies = enabled
        continue
      }
      if (id === 'channelpoints') {
        providerHighlights = enabled
        continue
      }

      if (type === 'message' && typeof entry.pattern === 'string' && entry.pattern.trim()) {
        highlights.push({
          id: uniqueId('chatterino-hl-msg', id || String(index + 1)),
          ...(name ? { name } : {}),
          target: 'message',
          pattern: entry.pattern,
          enabled,
          regex: entry.regex === true,
          caseSensitive: entry.caseSensitive === true,
          wholeWord: false,
          color,
          mentions,
          sound,
          flash,
        })
      } else if (type === 'user' && typeof entry.username === 'string' && entry.username.trim()) {
        highlights.push({
          id: uniqueId('chatterino-hl-user', id || entry.username),
          ...(name ? { name } : {}),
          target: 'user',
          pattern: entry.username.trim(),
          enabled,
          regex: false,
          caseSensitive: false,
          wholeWord: false,
          color,
          mentions,
          sound,
          flash,
        })
      } else if (
        type === 'badge' &&
        typeof entry.badgeName === 'string' &&
        entry.badgeName.trim()
      ) {
        highlights.push({
          id: uniqueId('chatterino-hl-badge', id || entry.badgeName),
          ...(name ? { name } : {}),
          target: 'badge',
          pattern: entry.badgeName.trim(),
          enabled,
          regex: false,
          caseSensitive: false,
          wholeWord: false,
          color,
          mentions,
          sound,
          flash,
        })
      } else if (
        type === 'filter' &&
        typeof entry.filterText === 'string' &&
        entry.filterText.trim()
      ) {
        highlights.push({
          id: uniqueId('chatterino-hl-filter', id || String(index + 1)),
          ...(name ? { name } : {}),
          target: 'filter',
          pattern: entry.filterText.trim(),
          enabled,
          regex: false,
          caseSensitive: false,
          wholeWord: false,
          color,
          mentions,
          sound,
          flash,
        })
      }
    }
  } else {
    // 2. Classic Chatterino / Leafyrino / Moltorino / Sloperino / Jilchat highlights.
    const legacyMessages = getArray(settingsJson, ['highlighting', 'highlights']) ?? []
    for (let index = 0; index < legacyMessages.length; index++) {
      const entry = legacyMessages[index]
      if (!isRecord(entry) || typeof entry.pattern !== 'string' || !entry.pattern.trim()) continue
      highlights.push({
        id: uniqueId('chatterino-hl-msg', String(index + 1)),
        target: 'message',
        pattern: entry.pattern,
        enabled: true,
        regex: entry.regex === true,
        caseSensitive: entry.case === true,
        wholeWord: false,
        color:
          convertQtColorToCssHex(
            typeof entry.color === 'string' ? entry.color : undefined,
            DEFAULT_HIGHLIGHT_HEX,
          ) ?? DEFAULT_HIGHLIGHT_HEX,
        mentions: entry.showInMentions !== false,
        sound: entry.sound === true,
        flash: entry.alert !== false,
      })
    }

    const legacyUsers = getArray(settingsJson, ['highlighting', 'users']) ?? []
    for (let index = 0; index < legacyUsers.length; index++) {
      const entry = legacyUsers[index]
      if (!isRecord(entry) || typeof entry.pattern !== 'string' || !entry.pattern.trim()) continue
      highlights.push({
        id: uniqueId('chatterino-hl-user', entry.pattern),
        target: 'user',
        pattern: entry.pattern.trim(),
        enabled: true,
        regex: entry.regex === true,
        caseSensitive: entry.case === true,
        wholeWord: false,
        color:
          convertQtColorToCssHex(
            typeof entry.color === 'string' ? entry.color : undefined,
            DEFAULT_HIGHLIGHT_HEX,
          ) ?? DEFAULT_HIGHLIGHT_HEX,
        mentions: entry.showInMentions !== false,
        sound: entry.sound === true,
        flash: entry.alert !== false,
      })
    }

    const legacyBadges = getArray(settingsJson, ['highlighting', 'badges']) ?? []
    for (let index = 0; index < legacyBadges.length; index++) {
      const entry = legacyBadges[index]
      if (!isRecord(entry) || typeof entry.name !== 'string' || !entry.name.trim()) continue
      const displayName =
        typeof entry.displayName === 'string' && entry.displayName.trim()
          ? entry.displayName.trim().slice(0, 100)
          : undefined
      highlights.push({
        id: uniqueId('chatterino-hl-badge', entry.name),
        ...(displayName ? { name: displayName } : {}),
        target: 'badge',
        pattern: entry.name.trim(),
        enabled: true,
        regex: false,
        caseSensitive: false,
        wholeWord: false,
        color:
          convertQtColorToCssHex(
            typeof entry.color === 'string' ? entry.color : undefined,
            DEFAULT_HIGHLIGHT_HEX,
          ) ?? DEFAULT_HIGHLIGHT_HEX,
        mentions: entry.showInMentions === true,
        sound: entry.sound === true,
        flash: entry.alert !== false,
      })
    }

    const selfEnabled = getBool(settingsJson, [
      'highlighting',
      'selfHighlight',
      'nameIsHighlightKeyword',
    ])
    const selfColorRgba = convertQtColorToRgba(
      getString(settingsJson, ['highlighting', 'selfHighlightColor']),
    )
    if (selfEnabled !== undefined || selfColorRgba) {
      selfPing = {
        ...(selfEnabled !== undefined ? { enabled: selfEnabled } : {}),
        ...(selfColorRgba ? { color: selfColorRgba } : {}),
      }
    }

    const ownEnabled = getBool(settingsJson, ['highlighting', 'selfMessageHighlight', 'enabled'])
    if (ownEnabled !== undefined) highlightOwnMessages = ownEnabled

    const threadEnabled = getBool(settingsJson, [
      'highlighting',
      'thread',
      'nameIsHighlightKeyword',
    ])
    if (threadEnabled !== undefined) highlightReplies = threadEnabled

    const redeemedEnabled = getBool(settingsJson, [
      'highlighting',
      'redeemedHighlight',
      'highlighted',
    ])
    if (redeemedEnabled !== undefined) providerHighlights = redeemedEnabled
  }

  // 3. Highlight blacklist -> `suppress-highlights` user ignore rules.
  const blacklist = getArray(settingsJson, ['highlighting', 'blacklist']) ?? []
  for (let index = 0; index < blacklist.length; index++) {
    const entry = blacklist[index]
    if (!isRecord(entry) || typeof entry.pattern !== 'string' || !entry.pattern.trim()) continue
    ignores.push({
      id: uniqueId('chatterino-bl-user', entry.pattern),
      target: 'user',
      pattern: entry.pattern.trim(),
      enabled: true,
      regex: entry.regex === true,
      caseSensitive: false,
      wholeWord: false,
      placeholder: false,
      action: 'suppress-highlights',
    })
  }

  // 4. Ignored phrases (`/ignore/phrases`).
  const fallbackReplace = getString(settingsJson, ['ignore', 'ignoredPhraseReplace']) ?? '***'
  const phrases = getArray(settingsJson, ['ignore', 'phrases']) ?? []
  for (let index = 0; index < phrases.length; index++) {
    const entry = phrases[index]
    if (!isRecord(entry) || typeof entry.pattern !== 'string' || !entry.pattern.trim()) continue
    const isBlock = entry.isBlock === true
    const replaceWith =
      typeof entry.replaceWith === 'string' && entry.replaceWith.length > 0
        ? entry.replaceWith.slice(0, 1000)
        : fallbackReplace.slice(0, 1000)
    ignores.push({
      id: uniqueId('chatterino-ign-msg', String(index + 1)),
      target: 'message',
      pattern: entry.pattern,
      enabled: true,
      regex: entry.regex === true,
      caseSensitive: entry.caseSensitive !== false,
      wholeWord: false,
      placeholder: false,
      action: isBlock ? 'hide' : 'replace',
      ...(isBlock ? {} : { replacement: replaceWith }),
    })
  }

  // 5. Saved filters (`/filtering/filters`).
  const rawFilters = getArray(settingsJson, ['filtering', 'filters']) ?? []
  for (let index = 0; index < rawFilters.length; index++) {
    const entry = rawFilters[index]
    if (
      !isRecord(entry) ||
      typeof entry.name !== 'string' ||
      !entry.name.trim() ||
      typeof entry.filter !== 'string' ||
      !entry.filter.trim()
    ) {
      continue
    }
    const sourceId = typeof entry.id === 'string' && entry.id.trim() ? entry.id.trim() : undefined
    filters.push({
      id: uniqueId('chatterino-flt', sourceId ?? entry.name),
      ...(sourceId ? { sourceId } : {}),
      name: entry.name.trim().slice(0, 100),
      expression: entry.filter.trim(),
    })
  }

  const excludeUserMessages = getBool(settingsJson, ['filtering', 'excludeUserMessages'])
  if (excludeUserMessages !== undefined) {
    filterOwnMessages = !excludeUserMessages
  }

  const nicknames = getArray(settingsJson, ['nicknames'])
  if (nicknames && nicknames.length > 0) {
    warnings.push(
      `Skipped ${nicknames.length} Chatterino nickname rule(s): TwirChat aliases require resolved user IDs and cannot be imported offline.`,
    )
  }

  if (highlights.length > 0) details.push(`${highlights.length} highlight rule(s)`)
  if (ignores.length > 0) details.push(`${ignores.length} ignore/blacklist rule(s)`)
  if (filters.length > 0) details.push(`${filters.length} saved filter(s)`)
  if (selfPing) details.push('self-ping highlight')

  const itemCount =
    highlights.length +
    ignores.length +
    filters.length +
    (selfPing ? 1 : 0) +
    (highlightOwnMessages !== undefined ? 1 : 0) +
    (highlightReplies !== undefined ? 1 : 0) +
    (providerHighlights !== undefined ? 1 : 0) +
    (filterOwnMessages !== undefined ? 1 : 0)

  if (itemCount === 0) return { details, warnings, itemCount: 0 }

  return {
    data: {
      highlights,
      ignores,
      filters,
      ...(highlightOwnMessages !== undefined ? { highlightOwnMessages } : {}),
      ...(highlightReplies !== undefined ? { highlightReplies } : {}),
      ...(providerHighlights !== undefined ? { providerHighlights } : {}),
      ...(filterOwnMessages !== undefined ? { filterOwnMessages } : {}),
      ...(selfPing ? { selfPing } : {}),
    },
    details,
    warnings,
    itemCount,
  }
}

function parseCommands(commandsJson: unknown): {
  data?: ImportedCommandItem[]
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const commands: ImportedCommandItem[] = []
  const warnings: string[] = []
  const details: string[] = []
  const seenNames = new Set<string>()
  let skipped = 0

  const rawCommands = getArray(commandsJson, ['commands']) ?? []
  for (let index = 0; index < rawCommands.length; index++) {
    const entry = rawCommands[index]
    if (!isRecord(entry) || typeof entry.name !== 'string' || typeof entry.func !== 'string') {
      continue
    }
    const name = entry.name.trim().replace(/^\//u, '').toLowerCase().replace(/\s+/gu, ' ')
    const template = entry.func.trim()
    if (
      !name ||
      name.length > 64 ||
      !/^[a-z][a-z0-9_-]*(?: [a-z0-9_-]+)*$/u.test(name) ||
      LOCAL_RESERVED_COMMANDS.has(name) ||
      !template ||
      template.length > 4000 ||
      template.split(/\r?\n/u).filter((line) => line.trim()).length > 5 ||
      seenNames.has(name)
    ) {
      skipped++
      continue
    }
    seenNames.add(name)
    commands.push({
      id: `chatterino-cmd-${name.replace(/\s+/gu, '-')}-${index + 1}`,
      name,
      template,
      showInMessageMenu: entry.showInMsgContextMenu === true,
    })
  }

  if (skipped > 0) {
    warnings.push(
      `Skipped ${skipped} command(s) with unsupported triggers, duplicates, or reserved names.`,
    )
  }
  if (commands.length > 0) {
    details.push(`${commands.length} custom command(s)`)
  }
  return {
    ...(commands.length > 0 ? { data: commands } : {}),
    details,
    warnings,
    itemCount: commands.length,
  }
}

function parseEmotes(settingsJson: unknown): {
  data?: ImportedEmotesData
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const details: string[] = []
  const warnings: string[] = []
  const enabled: Partial<Record<EmoteProvider, boolean>> = {}
  const communityBadges: Partial<CommunityBadgePreferences> = {}
  const data: ImportedEmotesData = {}

  const stvChannel = getBool(settingsJson, ['emotes', 'seventv', 'channel'])
  const stvGlobal = getBool(settingsJson, ['emotes', 'seventv', 'global'])
  if (stvChannel !== undefined || stvGlobal !== undefined) {
    enabled.seventv = (stvChannel ?? true) || (stvGlobal ?? true)
  }

  const bttvChannel = getBool(settingsJson, ['emotes', 'bttv', 'channel'])
  const bttvGlobal = getBool(settingsJson, ['emotes', 'bttv', 'global'])
  if (bttvChannel !== undefined || bttvGlobal !== undefined) {
    enabled.bttv = (bttvChannel ?? true) || (bttvGlobal ?? true)
  }

  const ffzChannel = getBool(settingsJson, ['emotes', 'ffz', 'channel'])
  const ffzGlobal = getBool(settingsJson, ['emotes', 'ffz', 'global'])
  if (ffzChannel !== undefined || ffzGlobal !== undefined) {
    enabled.ffz = (ffzChannel ?? true) || (ffzGlobal ?? true)
  }

  if (Object.keys(enabled).length > 0) data.enabled = enabled

  const zeroWidth = getBool(settingsJson, ['emotes', 'enableZeroWidthEmotes'])
  if (zeroWidth !== undefined) data.zeroWidth = zeroWidth

  const modifiers = getBool(settingsJson, ['emotes', 'enableModifiers'])
  if (modifiers !== undefined) data.modifiers = modifiers

  const personal = getBool(settingsJson, ['emotes', 'seventv', 'personal'])
  if (personal !== undefined) data.personal = personal

  const stvPresence = getBool(settingsJson, ['emotes', 'seventv', 'sendActivity'])
  const bttvPresence = getBool(settingsJson, ['emotes', 'bttv', 'sendActivity'])
  if (stvPresence !== undefined || bttvPresence !== undefined) {
    data.sendPresence = Boolean(stvPresence ?? bttvPresence)
  }

  const emojiCompletion = getBool(settingsJson, [
    'behaviour',
    'autocompletion',
    'emoteCompletionWithColon',
  ])
  if (emojiCompletion !== undefined) data.emojiCompletion = emojiCompletion

  const paints = getBool(settingsJson, ['misc', 'displaySevenTVPaints'])
  if (paints !== undefined) data.paints = paints

  const stvBadge = getBool(settingsJson, ['appearance', 'badges', 'seventv'])
  const bttvBadge = getBool(settingsJson, ['appearance', 'badges', 'bttv'])
  const ffzBadge = getBool(settingsJson, ['appearance', 'badges', 'ffz'])
  if (stvBadge !== undefined || bttvBadge !== undefined || ffzBadge !== undefined) {
    data.badges = (stvBadge ?? true) || (bttvBadge ?? true) || (ffzBadge ?? true)
  }

  const ffzap = getBool(settingsJson, ['appearance', 'badges', 'ffzap'])
  if (ffzap !== undefined) communityBadges.ffzap = ffzap

  const dankchat = getBool(settingsJson, ['appearance', 'badges', 'dankchat'])
  if (dankchat !== undefined) communityBadges.dankchat = dankchat

  const chatsen = getBool(settingsJson, ['appearance', 'badges', 'chatsen'])
  if (chatsen !== undefined) communityBadges.chatsen = chatsen

  const homiesDirect = getBool(settingsJson, ['appearance', 'badges', 'homies'])
  const homiesCustom = getBool(settingsJson, ['appearance', 'badges', 'homies', 'custom'])
  const homiesSupporter = getBool(settingsJson, ['appearance', 'badges', 'homies', 'supporter'])
  if (homiesDirect !== undefined) {
    communityBadges.homies = homiesDirect
  } else if (homiesCustom !== undefined || homiesSupporter !== undefined) {
    communityBadges.homies = (homiesCustom ?? true) || (homiesSupporter ?? true)
  }

  if (Object.keys(communityBadges).length > 0) data.communityBadges = communityBadges

  const itemCount =
    Object.keys(enabled).length +
    Object.keys(communityBadges).length +
    (data.zeroWidth !== undefined ? 1 : 0) +
    (data.modifiers !== undefined ? 1 : 0) +
    (data.personal !== undefined ? 1 : 0) +
    (data.sendPresence !== undefined ? 1 : 0) +
    (data.emojiCompletion !== undefined ? 1 : 0) +
    (data.paints !== undefined ? 1 : 0) +
    (data.badges !== undefined ? 1 : 0)

  if (itemCount === 0) return { details, warnings, itemCount: 0 }

  if (Object.keys(enabled).length > 0) details.push('emote providers')
  if (data.paints !== undefined) details.push('7TV paints')
  if (Object.keys(communityBadges).length > 0) {
    details.push(`${Object.keys(communityBadges).length} community badge provider(s)`)
  }
  return { data, details, warnings, itemCount }
}

function parseNotifications(settingsJson: unknown): {
  data?: ImportedNotificationsData
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const details: string[] = []
  const warnings: string[] = []
  const mutedChannels: string[] = []

  const soundEnabled = getBool(settingsJson, ['notifications', 'enablePlaySound'])
  const desktopEnabled = getBool(settingsJson, ['notifications', 'enableToast'])
  const alwaysPlaySound = getBool(settingsJson, ['highlighting', 'alwaysPlaySound'])
  const customSound =
    getBool(settingsJson, ['notifications', 'customPlaySound']) ??
    getBool(settingsJson, ['highlighting', 'useCustomSound'])
  const rawSoundPath =
    getString(settingsJson, ['notifications', 'highlightSoundPath']) ??
    getString(settingsJson, ['highlighting', 'highlightSoundPath'])
  const soundPath = customSound !== false ? convertSoundPath(rawSoundPath) : undefined

  const rawMuted = getArray(settingsJson, ['pings', 'muted']) ?? []
  const seenMuted = new Set<string>()
  for (const item of rawMuted) {
    if (typeof item !== 'string') continue
    const normalized = item.trim().replace(/^#/u, '').toLowerCase()
    if (!normalized || seenMuted.has(normalized)) continue
    seenMuted.add(normalized)
    mutedChannels.push(normalized)
  }

  const itemCount =
    (soundEnabled !== undefined ? 1 : 0) +
    (desktopEnabled !== undefined ? 1 : 0) +
    (alwaysPlaySound !== undefined ? 1 : 0) +
    (soundPath !== undefined ? 1 : 0) +
    mutedChannels.length

  if (itemCount === 0) return { details, warnings, itemCount: 0 }

  if (soundPath) details.push('custom alert sound')
  if (mutedChannels.length > 0) details.push(`${mutedChannels.length} muted channel(s)`)
  if (details.length === 0) details.push('sound & alert toggles')

  return {
    data: {
      ...(soundEnabled !== undefined ? { soundEnabled } : {}),
      ...(desktopEnabled !== undefined ? { desktopEnabled } : {}),
      ...(soundPath !== undefined ? { soundPath } : {}),
      ...(alwaysPlaySound !== undefined ? { backgroundOnly: !alwaysPlaySound } : {}),
      mutedChannels,
    },
    details,
    warnings,
    itemCount,
  }
}

function parseSimilarity(settingsJson: unknown): {
  data?: Partial<MessageSimilaritySettings>
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const data: Partial<MessageSimilaritySettings> = {}
  const details: string[] = []
  const warnings: string[] = []

  const enabled = getBool(settingsJson, ['similarity', 'similarityEnabled'])
  if (enabled !== undefined) data.enabled = enabled

  const hideSimilar = getBool(settingsJson, ['similarity', 'hideSimilar'])
  if (hideSimilar !== undefined) data.hideSimilar = hideSimilar

  const rawThreshold = getNumber(settingsJson, ['similarity', 'similarityPercentage'])
  if (rawThreshold !== undefined) {
    const normalized = rawThreshold > 1 ? rawThreshold / 100 : rawThreshold
    data.threshold = Math.max(0, Math.min(1, Math.round(normalized * 100) / 100))
  }

  const maxMessages = getNumber(settingsJson, ['similarity', 'hideSimilarMaxMessagesToCheck'])
  if (maxMessages !== undefined) {
    data.maxMessages = Math.max(0, Math.min(100, Math.trunc(maxMessages)))
  }

  const delaySeconds = getNumber(settingsJson, ['similarity', 'hideSimilarMaxDelay'])
  if (delaySeconds !== undefined) {
    data.delaySeconds = Math.max(0, Math.min(3600, Math.trunc(delaySeconds)))
  }

  const sameUserOnly = getBool(settingsJson, ['similarity', 'hideSimilarBySameUser'])
  if (sameUserOnly !== undefined) data.sameUserOnly = sameUserOnly

  const hideMyself = getBool(settingsJson, ['similarity', 'hideSimilarMyself'])
  if (hideMyself !== undefined) data.excludeOwn = !hideMyself

  const colorDisabled = getBool(settingsJson, ['similarity', 'colorSimilarDisabled'])
  if (colorDisabled !== undefined) data.graySimilar = colorDisabled

  const triggerHighlights = getBool(settingsJson, ['similarity', 'shownSimilarTriggerHighlights'])
  if (triggerHighlights !== undefined) data.shownSimilarTriggerHighlights = triggerHighlights

  const itemCount = Object.keys(data).length
  if (itemCount === 0) return { details, warnings, itemCount: 0 }
  details.push(
    data.threshold !== undefined
      ? `threshold ${Math.round(data.threshold * 100)}%`
      : `${itemCount} setting(s)`,
  )
  return { data, details, warnings, itemCount }
}

function parsePause(settingsJson: unknown): {
  data?: Partial<ChatPausePreferences>
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const data: Partial<ChatPausePreferences> = {}
  const details: string[] = []
  const warnings: string[] = []

  const hover = getNumber(settingsJson, ['behaviour', 'pauseOnHoverDuration'])
  if (hover !== undefined) {
    data.hoverSeconds = hover < 0 ? -1 : Math.min(300, hover)
    details.push(hover < 0 ? 'pause on hover (indefinite)' : `hover pause ${data.hoverSeconds}s`)
  }

  const modifier = getNumber(settingsJson, ['behaviour', 'pauseChatModifier'])
  if (modifier !== undefined) {
    data.modifier = decodeQtKeyboardModifier(modifier)
    if (data.modifier !== 'none') details.push(`modifier: ${data.modifier}`)
  }

  const doubleClickLinks = getBool(settingsJson, ['links', 'doubleClickToOpen'])
  if (doubleClickLinks !== undefined) {
    data.doubleClickLinks = doubleClickLinks
  }

  const itemCount = Object.keys(data).length
  if (itemCount === 0) return { details, warnings, itemCount: 0 }
  return { data, details, warnings, itemCount }
}

function parseStreamerMode(settingsJson: unknown): {
  data?: Partial<StreamerModeConfiguration>
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const details: string[] = []
  const warnings: string[] = []
  let mode: StreamerMode | undefined
  const enabledRaw = getNumber(settingsJson, ['streamerMode', 'enabled'])
  if (enabledRaw === 0) mode = 'off'
  else if (enabledRaw === 1) mode = 'on'
  else if (enabledRaw === 2) mode = 'auto'

  const settingsPatch: Partial<StreamerModeSettings> = {}
  const flagMap: readonly [keyof StreamerModeSettings, readonly string[]][] = [
    ['hideUsercardAvatars', ['hideUsercardAvatars']],
    ['hideLinkThumbnails', ['hideLinkThumbnails']],
    ['hideModActions', ['hideModActions']],
    ['hideRestrictedUsers', ['hideRestrictedUsers']],
    ['muteMentions', ['muteMentions']],
    ['suppressInlineWhispers', ['suppressInlineWhispers']],
    ['hideBlockedTermText', ['hideBlockedTermText']],
    ['hideViewerCountAndDuration', ['hideViewerCountAndDuration']],
    ['suppressLiveNotifications', ['supressLiveNotifications', 'suppressLiveNotifications']],
  ]

  for (const [targetKey, sourceKeys] of flagMap) {
    for (const sourceKey of sourceKeys) {
      const value = getBool(settingsJson, ['streamerMode', sourceKey])
      if (value !== undefined) {
        settingsPatch[targetKey] = value
        break
      }
    }
  }

  const flagCount = Object.keys(settingsPatch).length
  const itemCount = (mode ? 1 : 0) + flagCount
  if (itemCount === 0) return { details, warnings, itemCount: 0 }

  if (mode) details.push(`mode: ${mode}`)
  if (flagCount > 0) details.push(`${flagCount} privacy toggle(s)`)
  return {
    data: {
      ...(mode ? { mode } : {}),
      ...(flagCount > 0 ? { settings: { ...defaultStreamerPatch(), ...settingsPatch } } : {}),
    },
    details,
    warnings,
    itemCount,
  }
}

function defaultStreamerPatch(): StreamerModeSettings {
  return {
    hideUsercardAvatars: true,
    hideLinkThumbnails: true,
    hideModActions: true,
    hideRestrictedUsers: true,
    muteMentions: true,
    suppressInlineWhispers: true,
    hideBlockedTermText: true,
    hideViewerCountAndDuration: false,
    suppressLiveNotifications: false,
  }
}

function parseLogging(settingsJson: unknown): {
  data?: ImportedLoggingData
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const details: string[] = []
  const warnings: string[] = []
  const channels: { platform: Platform; channelId: string }[] = []

  const enabled = getBool(settingsJson, ['logging', 'enabled'])
  const rawPath = getString(settingsJson, ['logging', 'path'])?.trim()
  const directory = rawPath && isAbsolute(rawPath) ? rawPath : undefined
  const onlyLogListedChannels = getBool(settingsJson, ['logging', 'onlyLogListedChannels'])
  const twitchHistoryEnabled = getBool(settingsJson, [
    'misc',
    'twitch',
    'loadMessageHistoryOnConnect',
  ])

  const rawChannels = getArray(settingsJson, ['logging', 'channels']) ?? []
  const seen = new Set<string>()
  for (const entry of rawChannels) {
    const channelName = isRecord(entry)
      ? typeof entry.channelName === 'string'
        ? entry.channelName
        : ''
      : typeof entry === 'string'
        ? entry
        : ''
    const normalized = channelName.trim().replace(/^#/u, '').toLowerCase()
    if (!normalized || seen.has(normalized)) continue
    seen.add(normalized)
    channels.push({ platform: 'twitch', channelId: normalized })
  }

  const itemCount =
    (enabled !== undefined ? 1 : 0) +
    (directory ? 1 : 0) +
    (onlyLogListedChannels !== undefined ? 1 : 0) +
    (twitchHistoryEnabled !== undefined ? 1 : 0) +
    channels.length

  if (itemCount === 0) return { details, warnings, itemCount: 0 }
  if (directory) details.push('custom log folder')
  if (channels.length > 0) details.push(`${channels.length} logged channel(s)`)
  if (twitchHistoryEnabled !== undefined) details.push('Twitch recent history')

  return {
    data: {
      ...(enabled !== undefined ? { enabled } : {}),
      ...(directory ? { directory } : {}),
      ...(onlyLogListedChannels !== undefined ? { onlyLogListedChannels } : {}),
      ...(twitchHistoryEnabled !== undefined ? { twitchHistoryEnabled } : {}),
      channels,
    },
    details,
    warnings,
    itemCount,
  }
}

function parseImageUploader(settingsJson: unknown): {
  data?: Partial<ImageUploaderSettings>
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const details: string[] = []
  const warnings: string[] = []
  const url = getString(settingsJson, ['external', 'imageUploader', 'url'])?.trim()
  const formField = getString(settingsJson, ['external', 'imageUploader', 'formField'])?.trim()
  const headers = getString(settingsJson, ['external', 'imageUploader', 'headers'])?.trim()
  const imageLink = getString(settingsJson, ['external', 'imageUploader', 'link'])?.trim()
  const deletionLink = getString(settingsJson, [
    'external',
    'imageUploader',
    'deletionLink',
  ])?.trim()
  const enabled = getBool(settingsJson, ['external', 'imageUploader', 'enabled'])
  const confirm =
    getBool(settingsJson, ['misc', 'askOnImageUpload']) ??
    getBool(settingsJson, ['misc', 'dankerinoAlwaysAskUpload'])

  if (!url && enabled === undefined && !formField && !headers && !imageLink && !deletionLink) {
    return { details, warnings, itemCount: 0 }
  }

  const data: Partial<ImageUploaderSettings> = {
    ...(enabled !== undefined ? { enabled } : {}),
    ...(confirm !== undefined ? { confirm } : {}),
    ...(url !== undefined ? { requestUrl: url } : {}),
    ...(formField !== undefined ? { formField } : {}),
    ...(headers !== undefined ? { headers } : {}),
    ...(imageLink !== undefined ? { imageLink } : {}),
    ...(deletionLink !== undefined ? { deletionLink } : {}),
  }

  if (url) {
    try {
      const host = new URL(url).hostname
      details.push(host)
    } catch {
      details.push('custom upload endpoint')
    }
  } else {
    details.push('upload confirmation preference')
  }

  return { data, details, warnings, itemCount: Object.keys(data).length }
}

function parseStreamlink(settingsJson: unknown): {
  data?: ImportedStreamlinkData
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const details: string[] = []
  const warnings: string[] = []
  const useCustomPath = getBool(settingsJson, ['external', 'streamlink', 'useCustomPath'])
  const customPath = getString(settingsJson, ['external', 'streamlink', 'customPath'])?.trim()
  const qualityRaw = getString(settingsJson, ['external', 'streamlink', 'quality'])?.trim()
  const optionsRaw = [
    getString(settingsJson, ['external', 'streamlink', 'options'])?.trim() ?? '',
    getString(settingsJson, ['external', 'streamlink', 'optionsLatency'])?.trim() ?? '',
    getString(settingsJson, ['external', 'streamlink', 'optionsAds'])?.trim() ?? '',
  ]
    .filter(Boolean)
    .join(' ')

  if (useCustomPath === undefined && !customPath && !qualityRaw && !optionsRaw) {
    return { details, warnings, itemCount: 0 }
  }

  const executable = useCustomPath && customPath ? customPath : 'streamlink'
  const quality =
    (qualityRaw ? STREAMLINK_QUALITY_MAP[qualityRaw.toLowerCase()] : undefined) ?? 'best'
  const extraArgs = optionsRaw ? splitShellArgs(optionsRaw) : []
  const args = [...extraArgs, '{url}', quality]

  details.push(`${executable} (${quality})`)
  return {
    data: { executable, arguments: args },
    details,
    warnings,
    itemCount: 1,
  }
}

function mapTranslationProvider(raw: string | undefined): TranslationProvider | undefined {
  if (!raw) return undefined
  const key = raw.trim().toLowerCase().replaceAll('_', '-')
  if (key === 'google' || key === 'google-free') return 'google-free'
  if (key === 'microsoft' || key === 'bing' || key === 'microsoft-free') return 'microsoft-free'
  if (key === 'deepl') return 'deepl'
  if (key === 'libretranslate' || key === 'libre') return 'libretranslate'
  if (key === 'google-cloud' || key === 'googlecloud') return 'google-cloud'
  if (key === 'azure') return 'azure'
  return undefined
}

function mapOutgoingMode(raw: string | undefined): OutgoingTranslationMode | undefined {
  if (!raw) return undefined
  const key = raw.trim().toLowerCase()
  if (key === 'off' || key === 'preview' || key === 'send') return key
  return undefined
}

function parseTranslation(settingsJson: unknown): {
  data?: ImportedTranslationData
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const details: string[] = []
  const warnings: string[] = []
  const provider = mapTranslationProvider(
    getString(settingsJson, ['moltorino', 'client', 'translationProvider']),
  )
  const targetLanguage = getString(settingsJson, [
    'moltorino',
    'client',
    'messageTranslationTargetLanguage',
  ])?.trim()
  const outgoingMode = mapOutgoingMode(
    getString(settingsJson, ['moltorino', 'client', 'outgoingTranslationMode']),
  )
  const libreEndpoint = getString(settingsJson, [
    'moltorino',
    'client',
    'translationLibreEndpoint',
  ])?.trim()
  const azureEndpoint = getString(settingsJson, [
    'moltorino',
    'client',
    'translationAzureEndpoint',
  ])?.trim()
  const azureRegion = getString(settingsJson, [
    'moltorino',
    'client',
    'translationAzureRegion',
  ])?.trim()

  const channelMap = new Map<string, ImportedTranslationChannel>()
  const autoChannels =
    getArray(settingsJson, ['moltorino', 'translation', 'autoTranslateChannels']) ?? []
  for (const item of autoChannels) {
    if (typeof item !== 'string') continue
    const channelId = item.trim().replace(/^#/u, '').toLowerCase()
    if (!channelId) continue
    channelMap.set(channelId, {
      platform: 'twitch',
      channelId,
      incoming: true,
    })
  }

  const outgoingChannels =
    getArray(settingsJson, ['moltorino', 'translation', 'outgoingChannelSettings']) ?? []
  for (const item of outgoingChannels) {
    if (typeof item !== 'string') continue
    const parts = item.split('\t')
    const channelId = parts[0]?.trim().replace(/^#/u, '').toLowerCase()
    if (!channelId) continue
    const mode = mapOutgoingMode(parts[1])
    const target = parts[2]?.trim() || undefined
    const existing = channelMap.get(channelId) ?? { platform: 'twitch', channelId }
    channelMap.set(channelId, {
      ...existing,
      ...(mode ? { outgoingMode: mode } : {}),
      ...(target ? { targetLanguage: target } : {}),
    })
  }

  const channels = [...channelMap.values()]
  const itemCount =
    (provider ? 1 : 0) +
    (targetLanguage ? 1 : 0) +
    (outgoingMode ? 1 : 0) +
    (libreEndpoint ? 1 : 0) +
    (azureEndpoint ? 1 : 0) +
    (azureRegion ? 1 : 0) +
    channels.length

  if (itemCount === 0) return { details, warnings, itemCount: 0 }
  if (provider) details.push(`provider: ${provider}`)
  if (targetLanguage) details.push(`target: ${targetLanguage}`)
  if (channels.length > 0) details.push(`${channels.length} channel override(s)`)

  return {
    data: {
      ...(provider ? { provider } : {}),
      ...(targetLanguage ? { targetLanguage } : {}),
      ...(outgoingMode ? { outgoingMode } : {}),
      ...(libreEndpoint ? { libreEndpoint } : {}),
      ...(azureEndpoint ? { azureEndpoint } : {}),
      ...(azureRegion ? { azureRegion } : {}),
      channels,
    },
    details,
    warnings,
    itemCount,
  }
}

function parseHotkeys(settingsJson: unknown): {
  data?: ImportedHotkeysData
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const details: string[] = []
  const warnings: string[] = []
  const rawHotkeys = getPath(settingsJson, ['hotkeys'])
  if (!isRecord(rawHotkeys)) return { details, warnings, itemCount: 0 }

  const bindings: ImportedHotkeyItem[] = []
  const legacyHotkeys: Partial<HotkeySettings> = {}

  for (const [name, entry] of Object.entries(rawHotkeys)) {
    if (name === 'addedDefaults' || !isRecord(entry)) continue
    const rawCategory = typeof entry.category === 'string' ? entry.category.toLowerCase() : ''
    const category = HOTKEY_CATEGORY_MAP[rawCategory]
    const action = typeof entry.action === 'string' ? entry.action.trim() : ''
    const sequence = typeof entry.keySequence === 'string' ? entry.keySequence.trim() : ''
    if (!category || !action || !sequence) continue

    const keys = parseQtKeySequence(sequence)
    if (!keys) continue

    const rawArgs = Array.isArray(entry.arguments) ? entry.arguments : []
    const args = rawArgs.filter((arg): arg is string => typeof arg === 'string')

    bindings.push({
      id: `chatterino-hk-${name.toLowerCase().replace(/[^a-z0-9_-]+/gu, '-')}`.slice(0, 80),
      name: name.slice(0, 80),
      enabled: true,
      category,
      action,
      keys,
      arguments: args,
    })

    // Also mirror the 4 core navigation chords into legacy AppSettings.hotkeys.
    if (category === 'window' && keys.length === 1 && keys[0]) {
      if ((action === 'newTab' || action === 'newSplit') && !legacyHotkeys.newTab) {
        legacyHotkeys.newTab = keys[0]
      } else if (action === 'openTab' && args[0] === 'next' && !legacyHotkeys.nextTab) {
        legacyHotkeys.nextTab = keys[0]
      } else if (action === 'openTab' && args[0] === 'previous' && !legacyHotkeys.prevTab) {
        legacyHotkeys.prevTab = keys[0]
      } else if (action === 'openQuickSwitcher' && !legacyHotkeys.tabSelector) {
        legacyHotkeys.tabSelector = keys[0]
      }
    }
  }

  if (bindings.length === 0) return { details, warnings, itemCount: 0 }
  details.push(`${bindings.length} shortcut binding(s)`)
  return {
    data: { bindings, legacyHotkeys },
    details,
    warnings,
    itemCount: bindings.length,
  }
}

function normalizeSplitChannel(platformRaw: string, channelRaw: string): ImportedChannelRef | null {
  const platformKey = platformRaw.trim().toLowerCase()
  const rawName = channelRaw.trim().replace(/^#/u, '')
  if (!rawName) return null
  if (platformKey === 'twitch' || platformKey === 'misc' || platformKey === '') {
    const slug = rawName.toLowerCase()
    if (!/^[a-z0-9_]{1,50}$/u.test(slug)) return null
    return { platform: 'twitch', channelSlug: slug, displayName: rawName }
  }
  if (platformKey === 'kick') {
    const slug = rawName.toLowerCase()
    if (!/^[a-z0-9_-]{1,60}$/u.test(slug)) return null
    return { platform: 'kick', channelSlug: slug, displayName: rawName }
  }
  if (platformKey === 'youtube') {
    return { platform: 'youtube', channelSlug: rawName, displayName: rawName }
  }
  return null
}

function parseSplitNode(
  node: unknown,
  parentDirection: 'horizontal' | 'vertical',
  skippedSpecial: { count: number },
): ImportedSplitNode | null {
  if (!isRecord(node)) return null
  const type = typeof node.type === 'string' ? node.type.toLowerCase() : ''
  const flexRaw = parentDirection === 'vertical' ? node.flexv : node.flexh
  const flex = typeof flexRaw === 'number' && Number.isFinite(flexRaw) && flexRaw > 0 ? flexRaw : 1

  if (type === 'horizontal' || type === 'vertical') {
    const rawItems = Array.isArray(node.items) ? node.items : []
    const children: ImportedSplitNode[] = []
    for (const item of rawItems) {
      const child = parseSplitNode(item, type, skippedSpecial)
      if (child) children.push(child)
    }
    if (children.length === 0) return null
    if (children.length === 1 && children[0]) return { ...children[0], flex }
    const total = children.reduce((sum, child) => sum + child.flex, 0) || children.length
    for (const child of children) {
      child.flex = Math.max(1, Math.round((child.flex / total) * 1000) / 10)
    }
    return {
      type: 'split',
      direction: type,
      flex,
      children,
    }
  }

  if (type === 'split') {
    const data = isRecord(node.data) ? node.data : {}
    const channelType = typeof data.type === 'string' ? data.type.toLowerCase() : 'twitch'
    const filterSourceIds = Array.isArray(node.filters)
      ? node.filters.filter((id): id is string => typeof id === 'string' && id.trim().length > 0)
      : []

    if (channelType === 'multi') {
      const rawChildren = Array.isArray(data.children) ? data.children : []
      const channels: ImportedChannelRef[] = []
      const seen = new Set<string>()
      for (const child of rawChildren) {
        if (!isRecord(child)) continue
        const ref = normalizeSplitChannel(
          typeof child.platform === 'string' ? child.platform : 'twitch',
          typeof child.channel === 'string'
            ? child.channel
            : typeof child.name === 'string'
              ? child.name
              : '',
        )
        if (!ref) continue
        const key = `${ref.platform}:${ref.channelSlug}`
        if (seen.has(key)) continue
        seen.add(key)
        channels.push(ref)
      }
      if (channels.length >= 2) {
        return {
          type: 'panel',
          flex,
          kind: 'feed',
          channels,
          filterSourceIds,
        }
      }
      if (channels.length === 1 && channels[0]) {
        return {
          type: 'panel',
          flex,
          kind: 'channel',
          channel: channels[0],
          filterSourceIds,
        }
      }
      skippedSpecial.count++
      return null
    }

    if (
      channelType === 'mentions' ||
      channelType === 'watching' ||
      channelType === 'whispers' ||
      channelType === 'live' ||
      channelType === 'automod' ||
      channelType === 'irc' ||
      channelType === 'none'
    ) {
      skippedSpecial.count++
      return null
    }

    const name =
      typeof data.channel === 'string' && data.channel.trim()
        ? data.channel
        : typeof data.name === 'string'
          ? data.name
          : ''
    const ref = normalizeSplitChannel(channelType, name)
    if (!ref) {
      skippedSpecial.count++
      return null
    }
    return {
      type: 'panel',
      flex,
      kind: 'channel',
      channel: ref,
      filterSourceIds,
    }
  }

  return null
}

function collectNodeChannels(node: ImportedSplitNode, out: Map<string, ImportedChannelRef>): void {
  if (node.type === 'split') {
    for (const child of node.children) collectNodeChannels(child, out)
    return
  }
  if (node.kind === 'channel') {
    const key = `${node.channel.platform}:${node.channel.channelSlug}`
    if (!out.has(key)) out.set(key, node.channel)
  } else {
    for (const ref of node.channels) {
      const key = `${ref.platform}:${ref.channelSlug}`
      if (!out.has(key)) out.set(key, ref)
    }
  }
}

function parseChannelsAndTabs(windowLayoutJson: unknown): {
  data?: ImportedChannelsData
  details: string[]
  warnings: string[]
  itemCount: number
} {
  const details: string[] = []
  const warnings: string[] = []
  const windows = getArray(windowLayoutJson, ['windows']) ?? []
  const tabs: ImportedTabItem[] = []
  const channelMap = new Map<string, ImportedChannelRef>()
  const skippedSpecial = { count: 0 }

  for (const win of windows) {
    if (!isRecord(win) || !Array.isArray(win.tabs)) continue
    for (const rawTab of win.tabs) {
      if (!isRecord(rawTab)) continue
      const root = parseSplitNode(rawTab.splits2, 'horizontal', skippedSpecial)
      if (!root) continue
      const normalizedRoot: ImportedSplitNode = { ...root, flex: 100 }
      collectNodeChannels(normalizedRoot, channelMap)
      const title =
        typeof rawTab.title === 'string' && rawTab.title.trim() ? rawTab.title.trim() : undefined
      const color = convertQtColorToOpaqueHex(
        typeof rawTab.tabColor === 'string' ? rawTab.tabColor : undefined,
      )
      tabs.push({
        ...(title ? { title } : {}),
        ...(color ? { color } : {}),
        selected: rawTab.selected === true,
        root: normalizedRoot,
      })
    }
  }

  const channels = [...channelMap.values()]
  if (skippedSpecial.count > 0) {
    warnings.push(
      `Skipped ${skippedSpecial.count} Chatterino-only split(s) (such as /mentions, /whispers, /live, or /watching).`,
    )
  }
  if (channels.length > 0) details.push(`${channels.length} channel(s)`)
  if (tabs.length > 0) details.push(`${tabs.length} tab(s)`)

  if (channels.length === 0 && tabs.length === 0) {
    return { details, warnings, itemCount: 0 }
  }
  return {
    data: { channels, tabs },
    details,
    warnings,
    itemCount: channels.length,
  }
}

export interface ParseChatterinoProfileInput {
  sourcePath: string
  settingsDir: string
  sourceKind?: 'directory' | 'bundle' | 'json'
  bundleFormat?: string
  hintClientKind?: ChatterinoClientKind
  files: ChatterinoSourceFiles
  settingsJson?: unknown
  commandsJson?: unknown
  windowLayoutJson?: unknown
  customThemeJson?: unknown
  fileWarnings?: readonly string[]
}

export function parseChatterinoProfile(
  input: ParseChatterinoProfileInput,
): ParsedChatterinoProfile {
  const detectedClient = detectChatterinoClientKind(input.settingsJson, input.sourcePath)
  const client =
    (detectedClient.kind === 'unknown' || detectedClient.kind === 'chatterino') &&
    input.hintClientKind
      ? { kind: input.hintClientKind, label: CLIENT_LABELS[input.hintClientKind] }
      : detectedClient
  const topWarnings = [...(input.fileWarnings ?? [])]

  const appearance = parseAppearance(input.settingsJson, input.customThemeJson)
  const moderation = parseChatterinoModeration({
    actions: getPath(input.settingsJson, ['moderation', 'actions']),
    timeoutButtons: getPath(input.settingsJson, ['timeouts', 'timeoutButtons']),
    timeoutButtonReasons: getPath(input.settingsJson, ['timeouts', 'timeoutButtonReasons']),
    banReason: getPath(input.settingsJson, ['timeouts', 'banReason']),
  })
  const rules = parseRules(input.settingsJson)
  const commands = parseCommands(input.commandsJson)
  const emotes = parseEmotes(input.settingsJson)
  const notifications = parseNotifications(input.settingsJson)
  const similarity = parseSimilarity(input.settingsJson)
  const pause = parsePause(input.settingsJson)
  const streamerMode = parseStreamerMode(input.settingsJson)
  const logging = parseLogging(input.settingsJson)
  const imageUploader = parseImageUploader(input.settingsJson)
  const streamlink = parseStreamlink(input.settingsJson)
  const translation = parseTranslation(input.settingsJson)
  const hotkeys = parseHotkeys(input.settingsJson)
  const channels = parseChannelsAndTabs(input.windowLayoutJson)

  const categoryEntries: readonly [
    ChatterinoImportCategory,
    { itemCount: number; details: string[]; warnings: string[] },
  ][] = [
    ['appearance', appearance],
    ['moderation', moderation],
    ['rules', rules],
    ['commands', commands],
    ['emotes', emotes],
    ['notifications', notifications],
    ['similarity', similarity],
    ['pause', pause],
    ['streamer-mode', streamerMode],
    ['logging', logging],
    ['image-uploader', imageUploader],
    ['streamlink', streamlink],
    ['translation', translation],
    ['hotkeys', hotkeys],
    ['channels', channels],
  ]

  const categories: ChatterinoImportPreviewCategory[] = categoryEntries.map(([id, parsed]) => ({
    id,
    available: parsed.itemCount > 0,
    itemCount: parsed.itemCount,
    details: parsed.details,
    warnings: parsed.warnings,
  }))

  return {
    sourcePath: input.sourcePath,
    settingsDir: input.settingsDir,
    clientKind: client.kind,
    clientLabel: client.label,
    files: input.files,
    preview: {
      sourcePath: input.sourcePath,
      settingsDir: input.settingsDir,
      sourceKind: input.sourceKind ?? 'directory',
      ...(input.bundleFormat ? { bundleFormat: input.bundleFormat } : {}),
      clientKind: client.kind,
      clientLabel: client.label,
      files: input.files,
      categories,
      warnings: topWarnings,
    },
    ...(appearance.data ? { appearance: appearance.data } : {}),
    ...(moderation.data ? { moderation: moderation.data } : {}),
    ...(rules.data ? { rules: rules.data } : {}),
    ...(commands.data ? { commands: commands.data } : {}),
    ...(emotes.data ? { emotes: emotes.data } : {}),
    ...(notifications.data ? { notifications: notifications.data } : {}),
    ...(similarity.data ? { similarity: similarity.data } : {}),
    ...(pause.data ? { pause: pause.data } : {}),
    ...(streamerMode.data ? { streamerMode: streamerMode.data } : {}),
    ...(logging.data ? { logging: logging.data } : {}),
    ...(imageUploader.data ? { imageUploader: imageUploader.data } : {}),
    ...(streamlink.data ? { streamlink: streamlink.data } : {}),
    ...(translation.data ? { translation: translation.data } : {}),
    ...(hotkeys.data ? { hotkeys: hotkeys.data } : {}),
    ...(channels.data ? { channels: channels.data } : {}),
  }
}
