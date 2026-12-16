import type { EmoteCatalogEntry } from '@twirchat/shared/protocol'
import { z } from 'zod'

import { readSettingValue, writeSettingValue } from '../store/settings-kv'
import { emoteProvider } from './provider-emotes'

const UNLOCKED_EMOTES_SETTING_KEY = 'twitch_unlocked_channel_point_emotes_v1'
const UNLOCK_TTL_MS = 24 * 60 * 60 * 1000
const MAX_UNLOCKED_ENTRIES = 200

export interface UnlockedTwitchEmote {
  id: string
  token: string
}

interface StoredUnlockedEmote extends UnlockedTwitchEmote {
  userId: string
  channel: string
  expiresAt: number
}

const storedUnlockedEmoteSchema = z.object({
  userId: z.string().min(1),
  channel: z.string().min(1),
  id: z.string().min(1),
  token: z.string().min(1),
  expiresAt: z.number().finite(),
})

const storedUnlockedEmotesSchema = z.array(storedUnlockedEmoteSchema)

let loaded = false
let entries: StoredUnlockedEmote[] = []

function normalizeChannel(channelSlug: string): string {
  return channelSlug.trim().replace(/^#/u, '').toLowerCase()
}

function loadIfNeeded(now: number): void {
  if (loaded) return
  loaded = true
  try {
    const raw = readSettingValue(UNLOCKED_EMOTES_SETTING_KEY)
    if (!raw) return
    const parsed = storedUnlockedEmotesSchema.safeParse(JSON.parse(raw))
    if (!parsed.success) return
    entries = parsed.data.filter((entry) => entry.expiresAt > now).slice(-MAX_UNLOCKED_ENTRIES)
  } catch {
    // Database may be uninitialized in isolated unit tests; keep in-memory state.
  }
}

function persist(): void {
  try {
    writeSettingValue({
      key: UNLOCKED_EMOTES_SETTING_KEY,
      value: JSON.stringify(entries),
    })
  } catch {
    // Database may be uninitialized in isolated unit tests.
  }
}

function prune(now: number): boolean {
  const before = entries.length
  entries = entries.filter((entry) => entry.expiresAt > now)
  return entries.length !== before
}

export function twitchUnlockedEmoteImageUrl(emoteId: string): string {
  return `https://static-cdn.jtvnw.net/emoticons/v2/${encodeURIComponent(emoteId)}/default/dark/3.0`
}

export function recordUnlockedTwitchEmote({
  userId,
  channelSlug,
  emote,
  now = Date.now(),
}: {
  userId: string
  channelSlug: string
  emote: UnlockedTwitchEmote
  now?: number
}): void {
  const normalizedUserId = userId.trim()
  const channel = normalizeChannel(channelSlug)
  const id = emote.id.trim()
  const token = emote.token.trim()
  if (!normalizedUserId || !channel || !id || !token) return
  loadIfNeeded(now)
  prune(now)
  entries = [
    ...entries.filter(
      (entry) =>
        !(entry.userId === normalizedUserId && entry.channel === channel && entry.id === id),
    ),
    {
      userId: normalizedUserId,
      channel,
      id,
      token,
      expiresAt: now + UNLOCK_TTL_MS,
    },
  ].slice(-MAX_UNLOCKED_ENTRIES)
  persist()
}

export function getUnlockedTwitchEmotes(
  userId: string | undefined,
  channelSlug: string,
  now = Date.now(),
): UnlockedTwitchEmote[] {
  const normalizedUserId = userId?.trim()
  const channel = normalizeChannel(channelSlug)
  if (!normalizedUserId || !channel) return []
  loadIfNeeded(now)
  if (prune(now)) persist()
  return entries
    .filter((entry) => entry.userId === normalizedUserId && entry.channel === channel)
    .map(({ id, token }) => ({ id, token }))
}

export function clearUnlockedTwitchEmotes(): void {
  loaded = true
  entries = []
  persist()
}

export function applyUnlockedTwitchEmotes(
  catalog: EmoteCatalogEntry[],
  unlocked: readonly UnlockedTwitchEmote[],
): EmoteCatalogEntry[] {
  if (!unlocked.length) return catalog
  const byId = new Map(unlocked.map((emote) => [emote.id, emote]))
  const byToken = new Map(unlocked.map((emote) => [emote.token, emote]))
  const matchedIds = new Set<string>()
  let changed = false

  const updated = catalog.map((entry) => {
    if (emoteProvider(entry) !== 'twitch') return entry
    const match =
      byId.get(entry.id) ?? (entry.source === 'channel' ? byToken.get(entry.alias) : undefined)
    if (!match) return entry
    matchedIds.add(match.id)
    if (!entry.locked && entry.source === 'channel' && entry.twitchEmoteType === 'channel_points')
      return entry
    changed = true
    const unlockedEntry: EmoteCatalogEntry = {
      ...entry,
      provider: 'twitch',
      source: 'channel',
      twitchEmoteType: 'channel_points',
    }
    delete unlockedEntry.locked
    delete unlockedEntry.ownerId
    delete unlockedEntry.ownerName
    delete unlockedEntry.ownerAvatarUrl
    return unlockedEntry
  })

  const additions: EmoteCatalogEntry[] = []
  for (const emote of unlocked) {
    if (matchedIds.has(emote.id)) continue
    changed = true
    additions.push({
      id: emote.id,
      alias: emote.token,
      name: emote.token,
      imageUrl: twitchUnlockedEmoteImageUrl(emote.id),
      provider: 'twitch',
      source: 'channel',
      animated: false,
      zeroWidth: false,
      aspectRatio: 1,
      twitchEmoteType: 'channel_points',
    })
  }

  if (!changed) return catalog
  return [...additions, ...updated]
}
