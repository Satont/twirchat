import {
  cloneModerationButtons,
  DEFAULT_MODERATION_BUTTONS,
  MAX_MODERATION_BUTTONS,
  type ModerationButtonConfig,
} from '@twirchat/shared/moderation-buttons'
import type {
  AppSettings,
  LayoutNode,
  PanelNode,
  WatchedChannel,
  WatchedChannelsLayout,
} from '@twirchat/shared/types'
import { z } from 'zod'

import type { ChannelActions } from '../../services/channel-actions'
import {
  DEFAULT_CHAT_PAUSE_PREFERENCES,
  validateChatPausePreferences,
} from '../../services/chat-pause'
import {
  CHATTERINO_IMPORT_CATEGORIES,
  detectChatterinoClientKind,
  discoverChatterinoDirectories,
  loadChatterinoFiles,
  parseChatterinoJsonText,
  parseChatterinoProfile,
  resolveChatterinoPaths,
  type ChatterinoBackendImportResult,
  type ChatterinoImportCategory,
  type ChatterinoImportMode,
  type ChatterinoImportPreview,
  type ChatterinoImportRequest,
  type ChatterinoImportSource,
  type DetectedChatterinoSource,
  type ImportedChannelRef,
  type ImportedSplitNode,
  type ParsedChatterinoProfile,
  type ResolvedImportedTab,
} from '../../services/chatterino-import'
import { validateEmotePreferences } from '../../services/emote-preferences'
import { MAX_LAYOUT_PANELS } from '../../services/layout-panels'
import {
  DEFAULT_MESSAGE_SIMILARITY_SETTINGS,
  validateMessageSimilaritySettings,
} from '../../services/message-similarity'
import { DEFAULT_EMOTE_PREFERENCES } from '../../services/provider-emotes'
import type { ProviderRuntime } from '../../services/provider-runtime'
import type { StreamerModeService } from '../../services/streamer-mode'
import { readSettingValue, writeSettingValue } from '../../store/settings-kv'
import { SettingsStore } from '../../store/settings-store'
import { WatchedChannelsLayoutStore } from '../../store/watched-channels-layout-store'
import { WatchedChannelStore } from '../../store/watched-channels-store'
import { MAX_FEED_SOURCES } from '../../views/main/utils/layout-tree'
import type { WatchedChannelManager } from '../../watched-channels/manager'
import { getChatLoggingSettings, saveChatLoggingSettings } from './chat-history'
import { getImageUploaderSettings, saveImageUploaderSettings } from './image-uploader'
import { translationApi } from './translation'
import { userPreferencesApi } from './user-preferences'

const importSourceSchema = z.discriminatedUnion('kind', [
  z.object({
    kind: z.literal('path'),
    path: z.string().trim().min(1).max(4096),
  }),
  z.object({
    kind: z.literal('json'),
    json: z
      .string()
      .trim()
      .min(1)
      .max(32 * 1024 * 1024),
    label: z.string().trim().max(120).optional(),
  }),
])

const importRequestSchema = z.object({
  source: importSourceSchema,
  categories: z.array(z.enum(CHATTERINO_IMPORT_CATEGORIES)).min(1),
  mode: z.enum(['merge', 'replace']),
})

interface ChatterinoImportDependencies {
  watchedChannelManager: Pick<WatchedChannelManager, 'addChannel' | 'getAll'>
  streamerMode?: Pick<StreamerModeService, 'getStatus' | 'setMode' | 'setSettings'>
  channelActions?: Pick<ChannelActions, 'getPlayerSettings' | 'savePlayerSettings'>
  providerRuntime?: Pick<ProviderRuntime, 'refreshPreferences' | 'warm'>
}

type ChannelImportOutcome =
  | { ok: true; ref: ImportedChannelRef; watched: WatchedChannel }
  | { ok: false; ref: ImportedChannelRef; error: unknown }

function readUiJson<T>(key: string, fallback: T, validate: (value: unknown) => T): T {
  const raw = readSettingValue(`gpuix_ui_${key}`)
  if (raw === null) return structuredClone(fallback)
  try {
    return validate(JSON.parse(raw))
  } catch {
    return structuredClone(fallback)
  }
}

function moderationButtonSignature(button: ModerationButtonConfig): string {
  switch (button.action) {
    case 'ban':
      return `ban:${(button.reason ?? '').toLowerCase()}`
    case 'timeout':
      return `timeout:${button.durationSeconds}:${(button.reason ?? '').toLowerCase()}`
    case 'warn':
      return `warn:${button.reason.toLowerCase()}`
    case 'delete_message':
      return 'delete_message'
    case 'unban':
      return 'unban'
    default: {
      const exhaustive: never = button
      return exhaustive
    }
  }
}

function mergeModerationButtons(
  existing: readonly ModerationButtonConfig[],
  incoming: readonly ModerationButtonConfig[],
  mode: ChatterinoImportMode,
  warnings: string[],
): ModerationButtonConfig[] {
  if (mode === 'replace') {
    return cloneModerationButtons(incoming.slice(0, MAX_MODERATION_BUTTONS))
  }
  const merged = cloneModerationButtons(existing)
  const seenIds = new Set(merged.map((button) => button.id))
  const seenSignatures = new Set(merged.map(moderationButtonSignature))
  let skippedForLimit = 0

  for (const button of incoming) {
    const signature = moderationButtonSignature(button)
    if (seenSignatures.has(signature)) continue
    if (merged.length >= MAX_MODERATION_BUTTONS) {
      skippedForLimit++
      continue
    }
    let id = button.id
    let suffix = 2
    while (seenIds.has(id)) {
      id = `${button.id}-${suffix++}`.slice(0, 64)
    }
    seenIds.add(id)
    seenSignatures.add(signature)
    merged.push({ ...button, id })
  }

  if (skippedForLimit > 0) {
    warnings.push(
      `Skipped ${skippedForLimit} inline moderation button(s) because TwirChat supports up to ${MAX_MODERATION_BUTTONS} buttons.`,
    )
  }
  return merged
}

function buildLayoutTree(
  node: ImportedSplitNode,
  channelIds: ReadonlyMap<string, string>,
  panelBudget: { remaining: number },
  paneFilterMap: Record<string, string[]>,
): LayoutNode | null {
  if (panelBudget.remaining <= 0) return null
  if (node.type === 'split') {
    const children: LayoutNode[] = []
    for (const child of node.children) {
      const built = buildLayoutTree(child, channelIds, panelBudget, paneFilterMap)
      if (built) children.push(built)
    }
    if (children.length === 0) return null
    if (children.length === 1 && children[0]) {
      return { ...children[0], flex: node.flex }
    }
    const total = children.reduce((sum, child) => sum + child.flex, 0) || children.length
    for (const child of children) {
      child.flex = Math.max(1, Math.round((child.flex / total) * 1000) / 10)
    }
    return {
      type: 'split',
      id: crypto.randomUUID(),
      direction: node.direction,
      children,
      flex: node.flex,
    }
  }

  panelBudget.remaining--
  const panelId = crypto.randomUUID()
  if (node.filterSourceIds.length > 0) {
    paneFilterMap[panelId] = [...node.filterSourceIds]
  }

  if (node.kind === 'channel') {
    const id = channelIds.get(`${node.channel.platform}:${node.channel.channelSlug}`)
    if (!id) return null
    const panel: PanelNode = {
      type: 'panel',
      id: panelId,
      content: { type: 'watched', channelId: id },
      flex: node.flex,
    }
    return panel
  }

  const sources = node.channels
    .map((ref) => channelIds.get(`${ref.platform}:${ref.channelSlug}`))
    .filter((id): id is string => typeof id === 'string' && id.length > 0)
    .slice(0, MAX_FEED_SOURCES)
    .map((channelId) => ({ channelId }))

  if (sources.length >= 2) {
    return {
      type: 'panel',
      id: panelId,
      content: { type: 'feed', sources },
      flex: node.flex,
    }
  }
  if (sources[0]) {
    return {
      type: 'panel',
      id: panelId,
      content: { type: 'watched', channelId: sources[0].channelId },
      flex: node.flex,
    }
  }
  return null
}

function firstPanelChannelId(node: LayoutNode): string | undefined {
  if (node.type === 'panel') {
    if (node.content.type === 'watched') return node.content.channelId
    return undefined
  }
  for (const child of node.children) {
    const found = firstPanelChannelId(child)
    if (found) return found
  }
  return undefined
}

async function ensureWatchedChannel(
  ref: ImportedChannelRef,
  dependencies: ChatterinoImportDependencies,
  existingByKey: Map<string, WatchedChannel>,
): Promise<WatchedChannel> {
  const key = `${ref.platform}:${ref.channelSlug}`
  const existing = existingByKey.get(key)
  if (existing) return existing

  const persisted = WatchedChannelStore.findByPlatformAndSlug(ref.platform, ref.channelSlug)
  if (persisted) {
    existingByKey.set(key, persisted)
    return persisted
  }

  void dependencies.providerRuntime?.warm(ref.platform, ref.channelSlug).catch(() => {})
  const added = await dependencies.watchedChannelManager.addChannel(ref.platform, ref.channelSlug)
  existingByKey.set(key, added)
  return added
}

async function loadProfileFromSource(
  source: ChatterinoImportSource,
): Promise<ParsedChatterinoProfile> {
  if (source.kind === 'json') {
    const unpacked = parseChatterinoJsonText(source.json)
    const label = source.label?.trim() || 'Pasted JSON'
    return parseChatterinoProfile({
      sourcePath: label,
      settingsDir: '',
      sourceKind: unpacked.bundleFormat ? 'bundle' : 'json',
      ...(unpacked.bundleFormat ? { bundleFormat: unpacked.bundleFormat } : {}),
      ...(unpacked.hintClientKind ? { hintClientKind: unpacked.hintClientKind } : {}),
      files: unpacked.files,
      settingsJson: unpacked.settingsJson,
      commandsJson: unpacked.commandsJson,
      windowLayoutJson: unpacked.windowLayoutJson,
      customThemeJson: unpacked.customThemeJson,
      fileWarnings: unpacked.warnings,
    })
  }

  const paths = await resolveChatterinoPaths(source.path)
  if (!paths) {
    throw new Error(
      'No Chatterino-compatible settings folder or export JSON file was found at that path.',
    )
  }
  const loaded = await loadChatterinoFiles(paths)
  return parseChatterinoProfile({
    sourcePath: loaded.paths.sourcePath,
    settingsDir: loaded.paths.settingsDir,
    sourceKind: loaded.sourceKind,
    ...(loaded.bundleFormat ? { bundleFormat: loaded.bundleFormat } : {}),
    ...(loaded.hintClientKind ? { hintClientKind: loaded.hintClientKind } : {}),
    files: loaded.paths.files,
    settingsJson: loaded.settingsJson,
    commandsJson: loaded.commandsJson,
    windowLayoutJson: loaded.windowLayoutJson,
    customThemeJson: loaded.customThemeJson,
    fileWarnings: loaded.warnings,
  })
}

export function createChatterinoImportApi(dependencies: ChatterinoImportDependencies) {
  return {
    async detectChatterinoSources(): Promise<DetectedChatterinoSource[]> {
      const directories = await discoverChatterinoDirectories()
      return Promise.all(
        directories.map(async (paths) => {
          const loaded = await loadChatterinoFiles(paths)
          const client = detectChatterinoClientKind(loaded.settingsJson, paths.sourcePath)
          return {
            id: paths.settingsDir,
            path: paths.sourcePath,
            settingsDir: paths.settingsDir,
            clientKind: client.kind,
            clientLabel: client.label,
            files: paths.files,
            modifiedAt: paths.modifiedAt,
          }
        }),
      )
    },

    async previewChatterinoImport(params: {
      source: ChatterinoImportSource
    }): Promise<ChatterinoImportPreview> {
      const { source } = z.object({ source: importSourceSchema }).parse(params)
      const parsed = await loadProfileFromSource(source)
      return parsed.preview
    },

    async applyChatterinoImport(
      params: ChatterinoImportRequest,
    ): Promise<ChatterinoBackendImportResult> {
      const request = importRequestSchema.parse(params)
      const parsed = await loadProfileFromSource(request.source)

      const selected = new Set<ChatterinoImportCategory>(request.categories)
      const importedCategories: ChatterinoImportCategory[] = []
      const counts: Partial<Record<ChatterinoImportCategory, number>> = {}
      const warnings: string[] = [...parsed.preview.warnings]

      let appSettings: AppSettings = SettingsStore.get()
      let appSettingsDirty = false
      const extraCommands = []

      // 1. Appearance & Chat
      if (selected.has('appearance') && parsed.appearance) {
        appSettings = {
          ...appSettings,
          ...parsed.appearance,
        }
        appSettingsDirty = true
        importedCategories.push('appearance')
        counts.appearance = Object.keys(parsed.appearance).length
      }

      // 2. Moderation (inline buttons + usercard timeout buttons/reasons)
      if (selected.has('moderation') && parsed.moderation) {
        let modCount = 0
        if (parsed.moderation.inlineButtons && parsed.moderation.inlineButtons.length > 0) {
          appSettings = {
            ...appSettings,
            showModerationButtons: parsed.moderation.showInlineButtons ?? true,
            moderationButtons: mergeModerationButtons(
              appSettings.moderationButtons ?? DEFAULT_MODERATION_BUTTONS,
              parsed.moderation.inlineButtons,
              request.mode,
              warnings,
            ),
          }
          appSettingsDirty = true
          modCount += parsed.moderation.inlineButtons.length
        }

        if (parsed.moderation.userCardSettings) {
          const currentMod = await userPreferencesApi.getModerationSettings()
          const incomingMod = parsed.moderation.userCardSettings
          const nextReasons =
            incomingMod.reasons !== undefined
              ? request.mode === 'replace'
                ? incomingMod.reasons
                : [...new Set([...currentMod.reasons, ...incomingMod.reasons])].slice(0, 30)
              : currentMod.reasons
          await userPreferencesApi.saveModerationSettings({
            timeouts: incomingMod.timeouts ?? currentMod.timeouts,
            reasons: nextReasons,
            defaultReason: incomingMod.defaultReason ?? currentMod.defaultReason,
          })
          modCount +=
            (incomingMod.timeouts ? incomingMod.timeouts.length : 0) +
            (incomingMod.reasons?.length ?? 0) +
            (incomingMod.defaultReason ? 1 : 0)
        }

        if (parsed.moderation.customCommandButtons.length > 0) {
          extraCommands.push(...parsed.moderation.customCommandButtons)
          modCount += parsed.moderation.customCommandButtons.length
        }

        const modCategory = parsed.preview.categories.find((cat) => cat.id === 'moderation')
        if (modCategory) warnings.push(...modCategory.warnings)
        importedCategories.push('moderation')
        counts.moderation = modCount
      }

      // 3. Rules (selfPing stored on AppSettings; highlights/ignores/filters validated in presentation)
      if (selected.has('rules') && parsed.rules) {
        if (parsed.rules.selfPing) {
          appSettings = {
            ...appSettings,
            selfPing: {
              enabled: parsed.rules.selfPing.enabled ?? appSettings.selfPing?.enabled ?? true,
              color:
                parsed.rules.selfPing.color ??
                appSettings.selfPing?.color ??
                'rgba(167, 139, 250, 0.15)',
            },
          }
          appSettingsDirty = true
        }
        const rulesCategory = parsed.preview.categories.find((cat) => cat.id === 'rules')
        if (rulesCategory) warnings.push(...rulesCategory.warnings)
        importedCategories.push('rules')
        counts.rules =
          parsed.rules.highlights.length +
          parsed.rules.ignores.length +
          parsed.rules.filters.length +
          (parsed.rules.selfPing ? 1 : 0)
      }

      // 4. Commands (validated and saved in presentation)
      const combinedCommands = [
        ...(selected.has('commands') && parsed.commands ? parsed.commands : []),
        ...extraCommands,
      ]
      if (selected.has('commands') && parsed.commands) {
        const cmdCategory = parsed.preview.categories.find((cat) => cat.id === 'commands')
        if (cmdCategory) warnings.push(...cmdCategory.warnings)
        importedCategories.push('commands')
        counts.commands = parsed.commands.length
      }

      // 5. Emotes & Cosmetics
      if (selected.has('emotes') && parsed.emotes) {
        const current = readUiJson(
          'emote_preferences_v1',
          DEFAULT_EMOTE_PREFERENCES,
          validateEmotePreferences,
        )
        const merged = validateEmotePreferences({
          ...current,
          ...(parsed.emotes.zeroWidth !== undefined ? { zeroWidth: parsed.emotes.zeroWidth } : {}),
          ...(parsed.emotes.modifiers !== undefined ? { modifiers: parsed.emotes.modifiers } : {}),
          ...(parsed.emotes.badges !== undefined ? { badges: parsed.emotes.badges } : {}),
          ...(parsed.emotes.paints !== undefined ? { paints: parsed.emotes.paints } : {}),
          ...(parsed.emotes.personal !== undefined ? { personal: parsed.emotes.personal } : {}),
          ...(parsed.emotes.sendPresence !== undefined
            ? { sendPresence: parsed.emotes.sendPresence }
            : {}),
          ...(parsed.emotes.emojiCompletion !== undefined
            ? { emojiCompletion: parsed.emotes.emojiCompletion }
            : {}),
          enabled: { ...current.enabled, ...parsed.emotes.enabled },
          communityBadges: { ...current.communityBadges, ...parsed.emotes.communityBadges },
        })
        writeSettingValue({ key: 'gpuix_ui_emote_preferences_v1', value: JSON.stringify(merged) })
        dependencies.providerRuntime?.refreshPreferences()
        importedCategories.push('emotes')
        counts.emotes = parsed.preview.categories.find((cat) => cat.id === 'emotes')?.itemCount ?? 1
      }

      // 6. Notifications (validated and saved in presentation)
      if (selected.has('notifications') && parsed.notifications) {
        importedCategories.push('notifications')
        counts.notifications =
          parsed.preview.categories.find((cat) => cat.id === 'notifications')?.itemCount ?? 1
      }

      // 7. Similar Messages
      if (selected.has('similarity') && parsed.similarity) {
        const current = readUiJson(
          'message_similarity_v1',
          DEFAULT_MESSAGE_SIMILARITY_SETTINGS,
          validateMessageSimilaritySettings,
        )
        const next = validateMessageSimilaritySettings({ ...current, ...parsed.similarity })
        writeSettingValue({ key: 'gpuix_ui_message_similarity_v1', value: JSON.stringify(next) })
        importedCategories.push('similarity')
        counts.similarity = Object.keys(parsed.similarity).length
      }

      // 8. Chat Pausing
      if (selected.has('pause') && parsed.pause) {
        const current = readUiJson(
          'ui.chatPause',
          { ...DEFAULT_CHAT_PAUSE_PREFERENCES },
          validateChatPausePreferences,
        )
        const next = validateChatPausePreferences({ ...current, ...parsed.pause })
        writeSettingValue({ key: 'gpuix_ui_ui.chatPause', value: JSON.stringify(next) })
        importedCategories.push('pause')
        counts.pause = Object.keys(parsed.pause).length
      }

      // 9. Streamer Mode
      if (selected.has('streamer-mode') && parsed.streamerMode && dependencies.streamerMode) {
        const current = dependencies.streamerMode.getStatus()
        if (parsed.streamerMode.mode) {
          await dependencies.streamerMode.setMode(parsed.streamerMode.mode)
        }
        if (parsed.streamerMode.settings) {
          await dependencies.streamerMode.setSettings({
            ...current.settings,
            ...parsed.streamerMode.settings,
          })
        }
        importedCategories.push('streamer-mode')
        counts['streamer-mode'] =
          parsed.preview.categories.find((cat) => cat.id === 'streamer-mode')?.itemCount ?? 1
      }

      // 10. History & Logging
      if (selected.has('logging') && parsed.logging) {
        const current = await getChatLoggingSettings()
        let nextChannels = current.channels
        if (parsed.logging.onlyLogListedChannels === false) {
          nextChannels = []
        } else if (parsed.logging.channels.length > 0) {
          if (request.mode === 'replace') {
            nextChannels = parsed.logging.channels
          } else {
            const seen = new Set(
              current.channels.map((ch) => `${ch.platform}:${ch.channelId.toLowerCase()}`),
            )
            nextChannels = [...current.channels]
            for (const channel of parsed.logging.channels) {
              const key = `${channel.platform}:${channel.channelId.toLowerCase()}`
              if (seen.has(key)) continue
              seen.add(key)
              nextChannels.push(channel)
            }
          }
        }
        await saveChatLoggingSettings({
          ...current,
          ...(parsed.logging.enabled !== undefined ? { enabled: parsed.logging.enabled } : {}),
          ...(parsed.logging.directory ? { directory: parsed.logging.directory } : {}),
          ...(parsed.logging.twitchHistoryEnabled !== undefined
            ? { twitchHistoryEnabled: parsed.logging.twitchHistoryEnabled }
            : {}),
          channels: nextChannels,
        })
        importedCategories.push('logging')
        counts.logging =
          parsed.preview.categories.find((cat) => cat.id === 'logging')?.itemCount ?? 1
      }

      // 11. Image Uploader
      if (selected.has('image-uploader') && parsed.imageUploader) {
        try {
          const current = await getImageUploaderSettings()
          if (current.provider === 'twir') {
            warnings.push(
              'Skipped Image Uploader because Twir OAuth uploader is active. Disconnect it first to import a custom Chatterino uploader.',
            )
          } else {
            await saveImageUploaderSettings({
              enabled: parsed.imageUploader.enabled ?? current.enabled,
              confirm: parsed.imageUploader.confirm ?? current.confirm,
              requestUrl: parsed.imageUploader.requestUrl ?? current.requestUrl,
              formField: parsed.imageUploader.formField ?? current.formField,
              headers: parsed.imageUploader.headers ?? current.headers,
              imageLink: parsed.imageUploader.imageLink ?? current.imageLink,
              deletionLink: parsed.imageUploader.deletionLink ?? current.deletionLink,
            })
            importedCategories.push('image-uploader')
            counts['image-uploader'] = Object.keys(parsed.imageUploader).length
          }
        } catch (error) {
          warnings.push(
            `Skipped Image Uploader: ${error instanceof Error ? error.message : String(error)}`,
          )
        }
      }

      // 12. Streamlink
      if (selected.has('streamlink') && parsed.streamlink && dependencies.channelActions) {
        try {
          const current = dependencies.channelActions.getPlayerSettings()
          await dependencies.channelActions.savePlayerSettings({
            ...current,
            streamlink: {
              executable: parsed.streamlink.executable,
              arguments: [...parsed.streamlink.arguments],
            },
          })
          importedCategories.push('streamlink')
          counts.streamlink = 1
        } catch (error) {
          warnings.push(
            `Skipped Streamlink: ${error instanceof Error ? error.message : String(error)}`,
          )
        }
      }

      // 13. Translation
      if (selected.has('translation') && parsed.translation) {
        try {
          const currentView = await translationApi.getTranslationSettings()
          const current = currentView.settings
          let nextChannels = current.channels
          if (parsed.translation.channels.length > 0) {
            if (request.mode === 'replace') {
              nextChannels = parsed.translation.channels
            } else {
              const byKey = new Map(
                current.channels.map((entry) => [
                  `${entry.platform}:${entry.channelId.toLowerCase()}`,
                  entry,
                ]),
              )
              for (const incoming of parsed.translation.channels) {
                const key = `${incoming.platform}:${incoming.channelId.toLowerCase()}`
                const existing = byKey.get(key)
                byKey.set(key, existing ? { ...existing, ...incoming } : incoming)
              }
              nextChannels = [...byKey.values()]
            }
          }
          await translationApi.saveTranslationSettings({
            ...current,
            ...(parsed.translation.provider ? { provider: parsed.translation.provider } : {}),
            ...(parsed.translation.targetLanguage
              ? { targetLanguage: parsed.translation.targetLanguage }
              : {}),
            ...(parsed.translation.outgoingMode
              ? { outgoingMode: parsed.translation.outgoingMode }
              : {}),
            ...(parsed.translation.libreEndpoint
              ? { libreEndpoint: parsed.translation.libreEndpoint }
              : {}),
            ...(parsed.translation.azureEndpoint
              ? { azureEndpoint: parsed.translation.azureEndpoint }
              : {}),
            ...(parsed.translation.azureRegion !== undefined
              ? { azureRegion: parsed.translation.azureRegion }
              : {}),
            channels: nextChannels,
          })
          importedCategories.push('translation')
          counts.translation =
            parsed.preview.categories.find((cat) => cat.id === 'translation')?.itemCount ?? 1
        } catch (error) {
          warnings.push(
            `Skipped Translation: ${error instanceof Error ? error.message : String(error)}`,
          )
        }
      }

      // 14. Hotkeys (legacy hotkeys on AppSettings; full bindings validated in presentation)
      if (selected.has('hotkeys') && parsed.hotkeys) {
        if (Object.keys(parsed.hotkeys.legacyHotkeys).length > 0) {
          appSettings = {
            ...appSettings,
            hotkeys: {
              ...appSettings.hotkeys,
              ...parsed.hotkeys.legacyHotkeys,
            },
          }
          appSettingsDirty = true
        }
        importedCategories.push('hotkeys')
        counts.hotkeys = parsed.hotkeys.bindings.length
      }

      // 15. Channels & Tabs (`window-layout.json`)
      const resolvedTabs: ResolvedImportedTab[] = []
      if (selected.has('channels') && parsed.channels) {
        const existingByKey = new Map<string, WatchedChannel>()
        for (const existing of dependencies.watchedChannelManager.getAll()) {
          existingByKey.set(`${existing.platform}:${existing.channelSlug.toLowerCase()}`, existing)
        }

        const channelIds = new Map<string, string>()
        let addedCount = 0
        const channelResults: ChannelImportOutcome[] = await Promise.all(
          parsed.channels.channels.map(async (ref): Promise<ChannelImportOutcome> => {
            try {
              const watched = await ensureWatchedChannel(ref, dependencies, existingByKey)
              return { ok: true, ref, watched }
            } catch (error) {
              return { ok: false, ref, error }
            }
          }),
        )
        for (const outcome of channelResults) {
          if (outcome.ok) {
            channelIds.set(`${outcome.ref.platform}:${outcome.ref.channelSlug}`, outcome.watched.id)
            addedCount++
          } else {
            warnings.push(
              `Skipped channel ${outcome.ref.platform}/${outcome.ref.channelSlug}: ${
                outcome.error instanceof Error ? outcome.error.message : String(outcome.error)
              }`,
            )
          }
        }

        const now = Date.now()
        const usedTabIds = new Set<string>()
        for (const tab of parsed.channels.tabs) {
          const paneFilterMap: Record<string, string[]> = {}
          const panelBudget = { remaining: MAX_LAYOUT_PANELS }
          const root = buildLayoutTree(tab.root, channelIds, panelBudget, paneFilterMap)
          if (!root) continue
          const primaryChannelId =
            root.type === 'panel' && root.content.type === 'watched'
              ? root.content.channelId
              : firstPanelChannelId(root)
          const tabId =
            root.type === 'panel' &&
            root.content.type === 'watched' &&
            !usedTabIds.has(root.content.channelId)
              ? root.content.channelId
              : `tab-${crypto.randomUUID()}`
          usedTabIds.add(tabId)

          const layout: WatchedChannelsLayout = {
            version: 2,
            root: { ...root, flex: 100 },
            meta: { createdAt: now, updatedAt: now },
          }
          WatchedChannelsLayoutStore.set(tabId, layout)
          resolvedTabs.push({
            tabId,
            ...(tab.title ? { title: tab.title } : {}),
            ...(tab.color ? { color: tab.color } : {}),
            ...(primaryChannelId ? { primaryChannelId } : {}),
            selected: tab.selected,
            paneFilterMap,
          })
        }

        const channelsCategory = parsed.preview.categories.find((cat) => cat.id === 'channels')
        if (channelsCategory) warnings.push(...channelsCategory.warnings)
        importedCategories.push('channels')
        counts.channels = addedCount
      }

      if (appSettingsDirty) {
        SettingsStore.set(appSettings)
      }

      return {
        clientKind: parsed.clientKind,
        clientLabel: parsed.clientLabel,
        importedCategories,
        counts,
        warnings,
        presentation: {
          mode: request.mode,
          ...(selected.has('rules') && parsed.rules ? { rules: parsed.rules } : {}),
          ...(combinedCommands.length > 0 ? { commands: combinedCommands } : {}),
          ...(selected.has('notifications') && parsed.notifications
            ? { notifications: parsed.notifications }
            : {}),
          ...(selected.has('hotkeys') && parsed.hotkeys ? { hotkeys: parsed.hotkeys } : {}),
          ...(resolvedTabs.length > 0
            ? { tabs: resolvedTabs, replaceTabs: request.mode === 'replace' }
            : {}),
        },
      }
    },
  }
}

export type ChatterinoImportApi = ReturnType<typeof createChatterinoImportApi>
