import { setLanguage, t } from '../../i18n'
import type {
  ChatterinoImportMode,
  ChatterinoImportRequest,
  ChatterinoImportResult,
  ImportedCommandItem,
  ImportedHotkeysData,
  ImportedNotificationsData,
  ImportedRulesData,
  ResolvedImportedTab,
} from '../../services/chatterino-import'
import type { DesktopApi } from '../backend/api'
import { validateCustomCommands, type CustomCommandDefinition } from '../commands'
import {
  HOTKEY_ACTIONS,
  hotkeyBindingsConflict,
  validateHotkeyConfiguration,
  type HotkeyAction,
  type HotkeyBinding,
  type HotkeyCategory,
} from '../hotkey-bindings'
import {
  validateChatRules,
  type ChatRules,
  type HighlightRule,
  type IgnoreRule,
  type SavedFilter,
} from '../message-rules'
import { actionBindingsPreferences } from './action-bindings'
import { settingsStore, tabChannelIdsStore, watchedChannelsStore } from './app'
import { chatPausePreferences } from './chat-pause'
import { chatRulesPreferences } from './chat-rules'
import {
  chatTabsStore,
  initializeChatTabs,
  type ChatTabConfiguration,
  type ChatTabMetadata,
} from './chat-tabs'
import { customCommandsStore, loadCustomCommands, saveCustomCommands } from './custom-commands'
import { emotePreferences } from './emote-preferences'
import { notificationPreferences } from './highlight-notifications'
import { applyImageUploaderSettings } from './image-uploader'
import { layoutStore } from './layout-state'
import { messageSimilarityPreferences } from './message-similarity'

function isValidActionForCategory(
  category: HotkeyCategory,
  action: string,
): action is HotkeyAction {
  const allowed: readonly string[] = HOTKEY_ACTIONS[category]
  return allowed.includes(action)
}

function nextUniqueId(base: string, existing: Set<string>): string {
  if (!existing.has(base)) {
    existing.add(base)
    return base
  }
  let counter = 2
  while (existing.has(`${base}-${counter}`)) counter++
  const id = `${base}-${counter}`
  existing.add(id)
  return id
}

function highlightSignature(rule: HighlightRule): string {
  return `${rule.target}:${rule.pattern}:${rule.regex}:${rule.caseSensitive}`
}

function ignoreSignature(rule: IgnoreRule): string {
  return `${rule.target}:${rule.pattern}:${rule.regex}:${rule.caseSensitive}:${rule.action ?? 'hide'}:${rule.replacement ?? ''}`
}

async function applyRulesImport(
  api: DesktopApi,
  incoming: ImportedRulesData,
  mode: ChatterinoImportMode,
  warnings: string[],
): Promise<Map<string, string>> {
  await chatRulesPreferences.load(api)
  const current = chatRulesPreferences.store.get().value
  const filterSourceIdMap = new Map<string, string>()

  const next: ChatRules =
    mode === 'replace'
      ? {
          highlights: [],
          ignores: [],
          filters: [],
          paneFilters: { ...current.paneFilters },
          highlightOwnMessages: incoming.highlightOwnMessages ?? current.highlightOwnMessages,
          highlightReplies: incoming.highlightReplies ?? current.highlightReplies,
          providerHighlights: incoming.providerHighlights ?? current.providerHighlights,
          filterOwnMessages: incoming.filterOwnMessages ?? current.filterOwnMessages,
        }
      : {
          highlights: [...current.highlights],
          ignores: [...current.ignores],
          filters: [...current.filters],
          paneFilters: { ...current.paneFilters },
          highlightOwnMessages: incoming.highlightOwnMessages ?? current.highlightOwnMessages,
          highlightReplies: incoming.highlightReplies ?? current.highlightReplies,
          providerHighlights: incoming.providerHighlights ?? current.providerHighlights,
          filterOwnMessages: incoming.filterOwnMessages ?? current.filterOwnMessages,
        }

  const usedIds = new Set<string>([
    ...next.highlights.map((item) => item.id),
    ...next.ignores.map((item) => item.id),
    ...next.filters.map((item) => item.id),
  ])
  const seenHighlights = new Set(next.highlights.map(highlightSignature))
  const seenIgnores = new Set(next.ignores.map(ignoreSignature))
  const seenFilterExpressions = new Map(
    next.filters.map((item) => [`${item.name.toLowerCase()}|${item.expression}`, item.id]),
  )

  const highlightChecks = await Promise.all(
    incoming.highlights.map(async (item) => {
      try {
        await validateChatRules({
          highlights: [item],
          ignores: [],
          filters: [],
          paneFilters: {},
          highlightOwnMessages: false,
          highlightReplies: true,
          providerHighlights: true,
          filterOwnMessages: true,
        })
        return { item, valid: true }
      } catch {
        return { item, valid: false }
      }
    }),
  )
  let skippedHighlights = 0
  for (const { item, valid } of highlightChecks) {
    if (next.highlights.length >= 1000) break
    if (!valid) {
      skippedHighlights++
      continue
    }
    if (seenHighlights.has(highlightSignature(item))) continue
    const id = nextUniqueId(item.id, usedIds)
    const candidate: HighlightRule = { ...item, id }
    seenHighlights.add(highlightSignature(candidate))
    next.highlights.push(candidate)
  }

  const ignoreChecks = await Promise.all(
    incoming.ignores.map(async (item) => {
      try {
        await validateChatRules({
          highlights: [],
          ignores: [item],
          filters: [],
          paneFilters: {},
          highlightOwnMessages: false,
          highlightReplies: true,
          providerHighlights: true,
          filterOwnMessages: true,
        })
        return { item, valid: true }
      } catch {
        return { item, valid: false }
      }
    }),
  )
  let skippedIgnores = 0
  for (const { item, valid } of ignoreChecks) {
    if (next.ignores.length >= 1000) break
    if (!valid) {
      skippedIgnores++
      continue
    }
    if (seenIgnores.has(ignoreSignature(item))) continue
    const id = nextUniqueId(item.id, usedIds)
    const candidate: IgnoreRule = { ...item, id }
    seenIgnores.add(ignoreSignature(candidate))
    next.ignores.push(candidate)
  }

  const filterChecks = await Promise.all(
    incoming.filters.map(async (item) => {
      try {
        await validateChatRules({
          highlights: [],
          ignores: [],
          filters: [{ id: item.id, name: item.name, expression: item.expression }],
          paneFilters: {},
          highlightOwnMessages: false,
          highlightReplies: true,
          providerHighlights: true,
          filterOwnMessages: true,
        })
        return { item, valid: true }
      } catch {
        return { item, valid: false }
      }
    }),
  )
  let skippedFilters = 0
  for (const { item, valid } of filterChecks) {
    if (next.filters.length >= 1000) break
    if (!valid) {
      skippedFilters++
      continue
    }
    const expressionKey = `${item.name.toLowerCase()}|${item.expression}`
    const existingId = seenFilterExpressions.get(expressionKey)
    if (existingId) {
      if (item.sourceId) filterSourceIdMap.set(item.sourceId, existingId)
      continue
    }
    const id = nextUniqueId(item.id, usedIds)
    const candidate: SavedFilter = {
      id,
      name: item.name,
      expression: item.expression,
    }
    seenFilterExpressions.set(expressionKey, candidate.id)
    if (item.sourceId) filterSourceIdMap.set(item.sourceId, candidate.id)
    next.filters.push(candidate)
  }

  if (skippedHighlights > 0) {
    warnings.push(`Skipped ${skippedHighlights} highlight rule(s) with invalid regex or syntax.`)
  }
  if (skippedIgnores > 0) {
    warnings.push(`Skipped ${skippedIgnores} ignore rule(s) with invalid regex or syntax.`)
  }
  if (skippedFilters > 0) {
    warnings.push(`Skipped ${skippedFilters} filter(s) with syntax not supported by TwirChat.`)
  }

  await chatRulesPreferences.save(api, next)
  return filterSourceIdMap
}

async function applyCommandsImport(
  api: DesktopApi,
  incoming: readonly ImportedCommandItem[],
  mode: ChatterinoImportMode,
  warnings: string[],
): Promise<void> {
  await loadCustomCommands(api)
  const current = customCommandsStore.get().commands
  const next: CustomCommandDefinition[] = mode === 'replace' ? [] : [...current]
  const usedIds = new Set(next.map((cmd) => cmd.id))
  const seenScopes = new Set(
    next.map((cmd) => `${cmd.name}:${cmd.platform ?? ''}:${cmd.channel ?? ''}`),
  )

  let skipped = 0
  for (const item of incoming) {
    if (next.length >= 100) {
      skipped++
      continue
    }
    const scope = `${item.name}::`
    if (seenScopes.has(scope)) continue
    const candidate: CustomCommandDefinition = {
      id: nextUniqueId(item.id, new Set(usedIds)),
      name: item.name,
      template: item.template,
      showInMessageMenu: item.showInMessageMenu,
    }
    try {
      validateCustomCommands([candidate])
      usedIds.add(candidate.id)
      seenScopes.add(scope)
      next.push(candidate)
    } catch {
      skipped++
    }
  }

  if (skipped > 0) {
    warnings.push(
      `Skipped ${skipped} custom command(s) that could not be validated or exceeded the 100-command limit.`,
    )
  }
  await saveCustomCommands(api, next)
}

async function applyNotificationsImport(
  api: DesktopApi,
  incoming: ImportedNotificationsData,
  mode: ChatterinoImportMode,
): Promise<void> {
  await notificationPreferences.load(api)
  const current = notificationPreferences.store.get().value
  const mutedChannels =
    incoming.mutedChannels.length > 0
      ? mode === 'replace'
        ? [...incoming.mutedChannels]
        : [...new Set([...current.mutedChannels, ...incoming.mutedChannels])]
      : current.mutedChannels

  await notificationPreferences.save(api, {
    ...current,
    ...(incoming.soundEnabled !== undefined ? { soundEnabled: incoming.soundEnabled } : {}),
    ...(incoming.desktopEnabled !== undefined ? { desktopEnabled: incoming.desktopEnabled } : {}),
    ...(incoming.soundPath !== undefined ? { soundPath: incoming.soundPath } : {}),
    ...(incoming.backgroundOnly !== undefined ? { backgroundOnly: incoming.backgroundOnly } : {}),
    mutedChannels,
  })
}

export function mergeImportedHotkeys(
  current: ReturnType<typeof validateHotkeyConfiguration>,
  incoming: ImportedHotkeysData,
  mode: ChatterinoImportMode,
  warnings: string[],
): ReturnType<typeof validateHotkeyConfiguration> {
  const nextBindings: HotkeyBinding[] = mode === 'replace' ? [] : [...current.bindings]
  const usedIds = new Set(nextBindings.map((item) => item.id))
  const seenCombos = new Set(
    nextBindings.map((item) => `${item.category}:${item.action}:${item.keys.join(',')}`),
  )

  let skipped = 0
  for (const item of incoming.bindings) {
    if (nextBindings.length >= 200 || !isValidActionForCategory(item.category, item.action)) {
      skipped++
      continue
    }

    const candidate: HotkeyBinding = {
      id: nextUniqueId(item.id, new Set(usedIds)),
      name: item.name,
      enabled: item.enabled,
      category: item.category,
      action: item.action,
      keys: [...item.keys],
      arguments: [...item.arguments],
    }
    let validated: HotkeyBinding | undefined
    try {
      validated = validateHotkeyConfiguration({
        bindings: [candidate],
        legacyNavigation: current.legacyNavigation,
      }).bindings[0]
    } catch {
      skipped++
      continue
    }
    if (!validated) {
      skipped++
      continue
    }

    const comboKey = `${validated.category}:${validated.action}:${validated.keys.join(',')}`
    if (seenCombos.has(comboKey)) continue
    const conflict = nextBindings.find((binding) => hotkeyBindingsConflict(binding, validated))
    if (conflict) {
      warnings.push(
        t('commands.hotkey.importedDisabled', {
          name: validated.name || validated.action,
          other: conflict.name || conflict.action,
        }),
      )
    }
    usedIds.add(validated.id)
    seenCombos.add(comboKey)
    nextBindings.push(conflict ? { ...validated, enabled: false } : validated)
  }

  if (skipped > 0) {
    warnings.push(
      `Skipped ${skipped} Chatterino hotkey binding(s) that were invalid or exceeded the import limit.`,
    )
  }
  return { bindings: nextBindings, legacyNavigation: current.legacyNavigation }
}

async function applyHotkeysImport(
  api: DesktopApi,
  incoming: ImportedHotkeysData,
  mode: ChatterinoImportMode,
  warnings: string[],
): Promise<void> {
  await actionBindingsPreferences.load(api)
  const current = actionBindingsPreferences.store.get().value
  await actionBindingsPreferences.save(api, mergeImportedHotkeys(current, incoming, mode, warnings))
}

async function applyTabsImport(
  api: DesktopApi,
  tabs: readonly ResolvedImportedTab[],
  replaceTabs: boolean,
  filterSourceIdMap: ReadonlyMap<string, string>,
): Promise<void> {
  const watched = await api.getWatchedChannels()
  watchedChannelsStore.set(watched)

  const existingState = chatTabsStore.get().value
  const openIds: string[] = replaceTabs ? [] : [...existingState.openIds]
  const metadata: Record<string, ChatTabMetadata> = replaceTabs ? {} : { ...existingState.metadata }

  for (const tab of tabs) {
    if (!openIds.includes(tab.tabId)) openIds.push(tab.tabId)
    metadata[tab.tabId] = {
      locked: false,
      ...(tab.primaryChannelId ? { channelId: tab.primaryChannelId } : {}),
      ...(tab.title ? { title: tab.title } : {}),
      ...(tab.color ? { color: tab.color } : {}),
    }
  }

  const nextConfig: ChatTabConfiguration = {
    version: 1,
    openIds,
    metadata,
    closed: existingState.closed,
    ...(existingState.closedSplits ? { closedSplits: existingState.closedSplits } : {}),
  }

  await api.setUiState({ key: 'chat_tabs_v1', value: JSON.stringify(nextConfig) })
  await api.setTabChannelIds({ ids: openIds })
  tabChannelIdsStore.set(openIds)
  chatTabsStore.update({ value: nextConfig, loaded: true, saving: false, error: null })

  // Refresh layouts in memory for every imported tab so split panes render immediately.
  const loadedLayouts = await Promise.all(
    tabs.map(async (tab) => ({
      tabId: tab.tabId,
      layout: await api.getWatchedChannelsLayout({ tabId: tab.tabId }),
    })),
  )
  layoutStore.modify((states) => {
    const updated = new Map(states)
    for (const { tabId, layout } of loadedLayouts) {
      if (layout) updated.set(tabId, { layout, isLoading: false, error: null })
    }
    return updated
  })

  // Bind imported per-split filters to the corresponding TwirChat pane IDs.
  if (filterSourceIdMap.size > 0) {
    const paneAdditions: Record<string, string[]> = {}
    for (const tab of tabs) {
      for (const [panelId, sourceIds] of Object.entries(tab.paneFilterMap)) {
        const mapped = sourceIds
          .map((sourceId) => filterSourceIdMap.get(sourceId))
          .filter((id): id is string => typeof id === 'string')
        if (mapped.length > 0) {
          paneAdditions[panelId] = [...new Set(mapped)]
        }
      }
    }
    if (Object.keys(paneAdditions).length > 0) {
      await chatRulesPreferences.load(api)
      const rules = chatRulesPreferences.store.get().value
      await chatRulesPreferences.save(api, {
        ...rules,
        paneFilters: { ...rules.paneFilters, ...paneAdditions },
      })
    }
  }

  await initializeChatTabs({ api })
}

/**
 * Runs a full Chatterino-family import: persists backend categories, validates and persists
 * GPUIX-owned categories (rules, commands, notifications, hotkeys, tabs), and reloads all
 * live UI stores so changes apply immediately without restarting TwirChat.
 */
export async function runChatterinoImport(
  api: DesktopApi,
  request: ChatterinoImportRequest,
): Promise<ChatterinoImportResult> {
  const result = await api.applyChatterinoImport(request)
  const warnings = [...result.warnings]
  const { presentation } = result

  let filterSourceIdMap = new Map<string, string>()

  if (presentation.rules) {
    filterSourceIdMap = await applyRulesImport(api, presentation.rules, presentation.mode, warnings)
  }

  if (presentation.commands && presentation.commands.length > 0) {
    await applyCommandsImport(api, presentation.commands, presentation.mode, warnings)
  }

  if (presentation.notifications) {
    await applyNotificationsImport(api, presentation.notifications, presentation.mode)
  }

  if (presentation.hotkeys) {
    await applyHotkeysImport(api, presentation.hotkeys, presentation.mode, warnings)
  }

  if (presentation.tabs && presentation.tabs.length > 0) {
    await applyTabsImport(
      api,
      presentation.tabs,
      presentation.replaceTabs === true,
      filterSourceIdMap,
    )
  }

  // Refresh backend-written settings & preference stores in memory so the UI reflects them immediately.
  const refreshedSettings = await api.getSettings()
  settingsStore.set(refreshedSettings)
  setLanguage(refreshedSettings.language)

  const reloads: Promise<unknown>[] = []
  if (result.importedCategories.includes('emotes')) reloads.push(emotePreferences.reload(api))
  if (result.importedCategories.includes('similarity')) {
    reloads.push(messageSimilarityPreferences.reload(api))
  }
  if (result.importedCategories.includes('pause')) reloads.push(chatPausePreferences.reload(api))
  if (result.importedCategories.includes('image-uploader')) {
    reloads.push(
      (async () => {
        applyImageUploaderSettings(await api.getImageUploaderSettings())
      })(),
    )
  }
  await Promise.allSettled(reloads)

  return {
    clientKind: result.clientKind,
    clientLabel: result.clientLabel,
    importedCategories: result.importedCategories,
    counts: result.counts,
    warnings,
  }
}
