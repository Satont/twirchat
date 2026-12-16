import type { EmoteCatalogEntry, EmoteSource } from '@twirchat/shared/protocol'

import { t } from '../../../i18n'
import { emoteProvider } from '../../../services/provider-emotes'

const EMOTE_SOURCES: EmoteSource[] = [
  'channel',
  'global',
  'seventv',
  'ffz',
  'bttv',
  'collectibles',
  'personal',
]

const ALWAYS_VISIBLE = new Set<EmoteSource>(['global', 'seventv', 'ffz', 'bttv'])

const PROVIDER_LABELS: Partial<Record<EmoteSource, string>> = {
  seventv: '7TV',
  bttv: 'BTTV',
  ffz: 'FFZ',
}

function sourceLabel(source: EmoteSource): string {
  switch (source) {
    case 'channel':
      return t('composer.emotes.channel')
    case 'global':
      return t('composer.emotes.global')
    case 'collectibles':
      return t('composer.emotes.collectibles')
    case 'personal':
      return t('composer.emotes.personal')
    default:
      return PROVIDER_LABELS[source] ?? source
  }
}

export interface EmoteGroup {
  source: EmoteSource
  label: string
  entries: EmoteCatalogEntry[]
  subGroups?: EmoteSubGroup[]
}

export interface EmoteSubGroup {
  label: string
  entries: EmoteCatalogEntry[]
}

export function filterEmoteEntries(
  entries: EmoteCatalogEntry[],
  query: string,
): EmoteCatalogEntry[] {
  if (!query) return entries
  const needle = query.toLowerCase()
  return entries.filter((entry) => entry.alias.toLowerCase().includes(needle))
}

export function isChannelPointsEmote(emote: Pick<EmoteCatalogEntry, 'twitchEmoteType'>): boolean {
  const type = emote.twitchEmoteType?.toLowerCase()
  return type === 'channel_points' || type === 'rewards' || type === 'unlocked'
}

function accessKey(
  emote: Pick<EmoteCatalogEntry, 'id' | 'source' | 'provider' | 'imageUrl'>,
): string {
  return `${emoteProvider(emote)}:${emote.id}`
}

/**
 * Favorite copies are stored without access state, so reflect the live
 * channel catalog's lock instead of trusting the saved entry.
 */
export function applyLiveEmoteLocks(
  entries: EmoteCatalogEntry[],
  catalog: readonly EmoteCatalogEntry[],
): EmoteCatalogEntry[] {
  const locked = new Set(catalog.filter((entry) => entry.locked).map((entry) => accessKey(entry)))
  return entries.map((entry) => {
    const isLocked = locked.has(accessKey(entry))
    if (isLocked) return entry.locked ? entry : { ...entry, locked: true }
    if (!entry.locked) return entry
    const unlocked: EmoteCatalogEntry = { ...entry }
    delete unlocked.locked
    return unlocked
  })
}

export function groupEmoteCatalog(entries: EmoteCatalogEntry[]): EmoteGroup[] {
  const groups: Record<EmoteSource, EmoteCatalogEntry[]> = {
    channel: [],
    global: [],
    seventv: [],
    ffz: [],
    bttv: [],
    collectibles: [],
    personal: [],
  }
  for (const entry of entries) {
    const { source } = entry
    if (source === 'collectibles' || source === 'personal') {
      groups[source].push(entry)
      continue
    }
    if (source === 'channel' || source === 'global') groups[source].push(entry)
    const provider = emoteProvider(entry)
    if (provider !== 'twitch') groups[provider].push(entry)
  }
  const result = EMOTE_SOURCES.filter(
    (source) => ALWAYS_VISIBLE.has(source) || groups[source].length > 0,
  ).map((source) => {
    const groupEntries = groups[source]
    if (source === 'channel' && groupEntries.length > 0) {
      const channelPoints = groupEntries.filter((e) => !e.locked && isChannelPointsEmote(e))
      const rest = channelPoints.length
        ? groupEntries.filter((e) => e.locked || !isChannelPointsEmote(e))
        : groupEntries
      const tier1 = rest.filter((e) => e.tier === 1)
      const tier2 = rest.filter((e) => e.tier === 2)
      const tier3 = rest.filter((e) => e.tier === 3)
      const noTier = rest.filter((e) => !e.tier)
      const subGroups: EmoteSubGroup[] = []
      if (channelPoints.length)
        subGroups.push({
          label: t('composer.emotes.channel.channelPoints'),
          entries: channelPoints,
        })
      if (noTier.length)
        subGroups.push({ label: t('composer.emotes.channel.noTier'), entries: noTier })
      if (tier1.length)
        subGroups.push({ label: t('composer.emotes.channel.tier1'), entries: tier1 })
      if (tier2.length)
        subGroups.push({ label: t('composer.emotes.channel.tier2'), entries: tier2 })
      if (tier3.length)
        subGroups.push({ label: t('composer.emotes.channel.tier3'), entries: tier3 })
      return { source, label: sourceLabel(source), entries: groupEntries, subGroups }
    }
    return { source, label: sourceLabel(source), entries: groupEntries }
  })
  return result
}
