import { providerImageSource } from '@twirchat/shared/emote-proxy'
import type { Badge, Platform } from '@twirchat/shared/types'
import { z } from 'zod'

export type CommunityBadgeProvider = 'ffzap' | 'dankchat' | 'chatsen' | 'homies' | 'twir'
export const COMMUNITY_BADGE_PROVIDERS: readonly CommunityBadgeProvider[] = [
  'ffzap',
  'dankchat',
  'chatsen',
  'homies',
  'twir',
]
export type CommunityBadgePreferences = Record<CommunityBadgeProvider, boolean>
export interface CommunityBadgeSelection {
  badges: boolean
  communityBadges: CommunityBadgePreferences
}
export const DEFAULT_COMMUNITY_BADGE_PREFERENCES: CommunityBadgePreferences = {
  ffzap: true,
  dankchat: true,
  chatsen: true,
  homies: true,
  twir: true,
}

type BadgeIndex = ReadonlyMap<string, readonly Badge[]>
type MutableBadgeIndex = Map<string, readonly Badge[]>
type BadgeIndexCache = WeakMap<object, BadgeIndex>
type BadgeIndexParser = (value: unknown) => BadgeIndex
type CommunityBadgeRequest = (url: string, ttl?: number) => Promise<unknown>
interface CommunityBadgeServiceOptions {
  /** Called right after a fetched raw payload is indexed so the caller can drop the raw JSON. */
  onConsumed?: (url: string) => void
  ttlMs?: number
}
interface ChatsenDefinition {
  badges: readonly Badge[]
  priority: number
}
interface TimedIndex {
  value: BadgeIndex
  expires: number
}

const COMMUNITY_BADGE_TTL_MS = 1_800_000
const EMPTY_INDEX: BadgeIndex = new Map()
const MAX_CATALOG_ENTRIES = 50_000
const MAX_ASSIGNMENTS = 200_000
const FFZAP_HELPERS = new Set(['11819690', '36442149', '29519423', '22025290', '4867723'])
const CHATSEN_PRIORITIES = new Map(
  [
    'developer',
    'early_supporter',
    'performance_artist',
    'early_bird',
    'relaxo',
    'patreon_tier4',
    'patreon_tier3s',
    'patreon_tier3',
    'patreon_tier2s',
    'patreon_tier2',
    'patreon_tier1s',
    'patreon_tier1',
  ].map((name, priority) => [name, priority]),
)

const rowSchema = z.record(z.string(), z.unknown())
const row = (value: unknown): Record<string, unknown> => rowSchema.safeParse(value).data ?? {}
const array = (value: unknown): unknown[] => (Array.isArray(value) ? value : [])
const string = (value: unknown): string =>
  typeof value === 'string' ? value : typeof value === 'number' ? String(value) : ''
const text = (value: unknown, fallback = ''): string =>
  (string(value).trim() || fallback).slice(0, 256)
const twitchId = (value: unknown): string => {
  const id = string(value).trim()
  return /^\d{1,20}$/.test(id) ? id : ''
}
const badgeId = (value: unknown): string => {
  const id = string(value).trim()
  return /^[A-Za-z0-9_-]{1,128}$/.test(id) ? id : ''
}
const image = (value: unknown): string | undefined => providerImageSource(string(value))?.href

function buildFfzApBadges(userId: string): readonly Badge[] | undefined {
  const imageUrl = image(`https://api.ffzap.com/v1/user/badge/${userId}/3`)
  if (!imageUrl) return undefined
  return [
    {
      id: `ffzap:${userId}`,
      type: 'ffzap',
      text:
        userId === '26964566'
          ? 'FFZ:AP Developer'
          : FFZAP_HELPERS.has(userId)
            ? 'FFZ:AP Helper'
            : 'FFZ:AP Supporter',
      imageUrl,
    },
  ]
}

/**
 * Compact FFZ:AP supporter index backed by a Set of user IDs.
 * Avoids pre-allocating tens of thousands of per-user Badge objects and wrapper arrays.
 */
class FfzApBadgeIndex implements ReadonlyMap<string, readonly Badge[]> {
  constructor(private readonly ids: ReadonlySet<string>) {}

  get size(): number {
    return this.ids.size
  }

  has(key: string): boolean {
    return this.ids.has(key)
  }

  get(key: string): readonly Badge[] | undefined {
    return this.ids.has(key) ? buildFfzApBadges(key) : undefined
  }

  forEach(
    callbackfn: (
      value: readonly Badge[],
      key: string,
      map: ReadonlyMap<string, readonly Badge[]>,
    ) => void,
    thisArg?: unknown,
  ): void {
    for (const key of this.ids) {
      const value = buildFfzApBadges(key)
      if (value) callbackfn.call(thisArg, value, key, this)
    }
  }

  *entries(): MapIterator<[string, readonly Badge[]]> {
    for (const key of this.ids) {
      const value = buildFfzApBadges(key)
      if (value) yield [key, value]
    }
  }

  keys(): MapIterator<string> {
    return this.ids.keys()
  }

  *values(): MapIterator<readonly Badge[]> {
    for (const key of this.ids) {
      const value = buildFfzApBadges(key)
      if (value) yield value
    }
  }

  [Symbol.iterator](): MapIterator<[string, readonly Badge[]]> {
    return this.entries()
  }
}

function putShared(
  index: MutableBadgeIndex,
  userId: string,
  badge: Badge,
  singleton: readonly Badge[],
  multiple = false,
): void {
  if (!multiple) {
    index.set(userId, singleton)
    return
  }
  const existing = index.get(userId)
  if (!existing) {
    index.set(userId, singleton)
    return
  }
  if (!existing.some((entry) => entry.id === badge.id)) index.set(userId, [...existing, badge])
}

export function indexFfzApBadges(value: unknown): BadgeIndex {
  const ids = new Set<string>()
  for (const item of array(value).slice(0, MAX_CATALOG_ENTRIES)) {
    const entry = row(item)
    const userId = twitchId(entry.id)
    if (userId) ids.add(userId)
  }
  return new FfzApBadgeIndex(ids)
}

export function indexDankChatBadges(value: unknown): BadgeIndex {
  const index: MutableBadgeIndex = new Map()
  for (const item of array(value).slice(0, MAX_CATALOG_ENTRIES)) {
    const entry = row(item)
    const name = text(entry.type)
    const imageUrl = image(entry.url)
    if (!name || name === 'DankChat Top Supporter' || !imageUrl) continue
    const badge: Badge = {
      id: `dankchat:${badgeId(name) || name.slice(0, 128)}`,
      type: 'dankchat',
      text: name,
      imageUrl,
    }
    const singleton: readonly Badge[] = [badge]
    for (const user of array(entry.users).slice(0, MAX_ASSIGNMENTS)) {
      const userId = twitchId(user)
      // Leafyrino's unordered first-wins is nondeterministic; payload order is stable here.
      if (userId && !index.has(userId)) index.set(userId, singleton)
    }
  }
  return index
}

export function indexChatsenBadges(value: unknown): BadgeIndex {
  const root = row(value)
  const definitions = new Map<string, ChatsenDefinition>()
  for (const item of array(root.badges).slice(0, MAX_CATALOG_ENTRIES)) {
    const entry = row(item)
    const name = badgeId(entry.name)
    const imageUrl = image(entry.image)
    if (!name || !imageUrl) continue
    const description = text(entry.description)
    definitions.set(name, {
      badges: [
        {
          id: `chatsen:${name}`,
          type: 'chatsen',
          text: text(entry.title, name),
          ...(description ? { description } : {}),
          imageUrl,
        },
      ],
      priority: CHATSEN_PRIORITIES.get(name) ?? 999,
    })
  }
  const index: MutableBadgeIndex = new Map()
  for (const item of array(root.users).slice(0, MAX_CATALOG_ENTRIES)) {
    const entry = row(item)
    const userId = twitchId(entry.id)
    if (!userId) continue
    let selected: ChatsenDefinition | undefined
    for (const assignment of array(entry.badges).slice(0, 128)) {
      const definition = definitions.get(badgeId(row(assignment).badgeName))
      if (definition && (!selected || definition.priority < selected.priority))
        selected = definition
    }
    if (selected) index.set(userId, selected.badges)
  }
  return index
}

export function indexHomiesCustomBadges(value: unknown): BadgeIndex {
  const entries = Array.isArray(value) ? value : array(row(value).badges)
  const index: MutableBadgeIndex = new Map()
  for (const item of entries.slice(0, 20_000)) {
    const entry = row(item)
    const userId = twitchId(entry.userId)
    const imageUrl = image(entry.image3) ?? image(entry.image2) ?? image(entry.image1)
    if (!userId || !imageUrl) continue
    const id = badgeId(entry.badgeId) || userId
    // Match Leafyrino's last-wins behavior if a user has duplicate custom entries.
    index.set(userId, [
      {
        id: `homies-custom:${id}`,
        type: 'homies',
        text: text(entry.tooltip, 'Homies Custom Badge'),
        imageUrl,
      },
    ])
  }
  return index
}

export function indexTwirBadges(value: unknown): BadgeIndex {
  const index: MutableBadgeIndex = new Map()
  for (const item of array(value).slice(0, MAX_CATALOG_ENTRIES)) {
    const entry = row(item)
    const id = badgeId(entry.id)
    const name = text(entry.name, 'Twir Badge')
    const imageUrl = image(entry.url)
    if (!id || !imageUrl) continue
    const badge: Badge = { id: `twir:${id}`, type: 'twir', text: name, imageUrl }
    const singleton: readonly Badge[] = [badge]
    for (const user of array(entry.users).slice(0, MAX_ASSIGNMENTS)) {
      const userId = twitchId(user)
      if (userId) putShared(index, userId, badge, singleton, true)
    }
  }
  return index
}

function cachedIndex(value: unknown, cache: BadgeIndexCache, parse: BadgeIndexParser): BadgeIndex {
  if (!value || typeof value !== 'object') return EMPTY_INDEX
  const existing = cache.get(value)
  if (existing) return existing
  const parsed = parse(value)
  cache.set(value, parsed)
  return parsed
}

export function createCommunityBadgeService(
  request: CommunityBadgeRequest,
  options: CommunityBadgeServiceOptions = {},
) {
  const ttlMs = options.ttlMs ?? COMMUNITY_BADGE_TTL_MS
  const caches = {
    ffzap: new WeakMap<object, BadgeIndex>(),
    dankchat: new WeakMap<object, BadgeIndex>(),
    chatsen: new WeakMap<object, BadgeIndex>(),
    homies: new WeakMap<object, BadgeIndex>(),
    twir: new WeakMap<object, BadgeIndex>(),
  }
  const timed = new Map<string, TimedIndex>()

  const load = (
    enabled: boolean,
    url: string,
    cache: BadgeIndexCache,
    parse: BadgeIndexParser,
  ): Promise<BadgeIndex> => {
    if (!enabled) return Promise.resolve(EMPTY_INDEX)
    if (options.onConsumed) {
      const existing = timed.get(url)
      if (existing && existing.expires > Date.now()) return Promise.resolve(existing.value)
      return request(url, ttlMs)
        .then((value) => {
          options.onConsumed?.(url)
          const parsed = value && typeof value === 'object' ? parse(value) : EMPTY_INDEX
          timed.set(url, { value: parsed, expires: Date.now() + (value === null ? 30_000 : ttlMs) })
          return parsed
        })
        .catch(() => {
          options.onConsumed?.(url)
          if (existing) {
            existing.expires = Date.now() + 30_000
            return existing.value
          }
          return EMPTY_INDEX
        })
    }
    return request(url, ttlMs)
      .then((value) => cachedIndex(value, cache, parse))
      .catch(() => EMPTY_INDEX)
  }

  return {
    invalidate(): void {
      timed.clear()
    },
    async getBadges(
      platform: Platform,
      userId: string,
      selection: CommunityBadgeSelection,
    ): Promise<Badge[]> {
      if (platform !== 'twitch' || !selection.badges || !twitchId(userId)) return []
      const enabled = selection.communityBadges
      const catalogs = await Promise.all([
        load(enabled.ffzap, 'https://api.ffzap.com/v1/supporters', caches.ffzap, indexFfzApBadges),
        load(
          enabled.dankchat,
          'https://flxrs.com/api/badges',
          caches.dankchat,
          indexDankChatBadges,
        ),
        load(
          enabled.chatsen,
          'https://raw.githubusercontent.com/chatsen/resources/master/assets/data.json',
          caches.chatsen,
          indexChatsenBadges,
        ),
        load(
          enabled.homies,
          'https://chatterinohomies.com/api/badges/list',
          caches.homies,
          indexHomiesCustomBadges,
        ),
        load(enabled.twir, 'https://twir.app/api/v1/public/badges', caches.twir, indexTwirBadges),
      ])
      const result: Badge[] = []
      for (const catalog of catalogs) result.push(...(catalog.get(userId) ?? []))
      return result
    },
  }
}
