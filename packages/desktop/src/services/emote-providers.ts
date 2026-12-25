import { deleteOldestEntry } from './bounded-cache'
import { createCommunityBadgeService, type CommunityBadgeSelection } from './community-badges'
import {
  DEFAULT_EMOTE_PREFERENCES,
  mergeProviderEmotes,
  type EmotePreferences,
} from './provider-emotes'
import { fetchProviderMetadata } from './provider-relay'
export {
  DEFAULT_EMOTE_PREFERENCES,
  emoteProvider,
  mergeProviderEmotes,
  enrichProviderEmotes,
  createProviderEmoteEnricher,
  type EmotePreferences,
  type EmoteProvider,
} from './provider-emotes'
import type { EmoteCatalogEntry } from '@twirchat/shared/protocol'
import type { Badge, Platform } from '@twirchat/shared/types'

export type ProviderFetch = (url: string, init?: RequestInit) => Promise<Response>
const EMPTY_CACHED_CATALOG: EmoteCatalogEntry[] = []
interface FfzBadgeCatalog {
  byUserId: Map<string, Badge[]>
  byBadgeId: Map<string, Badge>
}
type Row = Record<string, unknown>
const isRow = (value: unknown): value is Row =>
  typeof value === 'object' && value !== null && !Array.isArray(value)
const row = (value: unknown): Row => (isRow(value) ? value : {})
const array = (value: unknown): unknown[] => (Array.isArray(value) ? value : [])
const string = (value: unknown): string =>
  typeof value === 'string' ? value : typeof value === 'number' ? String(value) : ''
const https = (value: unknown): string => {
  const url = string(value)
  return url.startsWith('//') ? `https:${url}` : /^https?:\/\//i.test(url) ? url : ''
}
const ratio = (width: unknown, height: unknown): number =>
  typeof width === 'number' && typeof height === 'number' && height > 0
    ? Math.min(10, Math.max(0.1, width / height))
    : 1
const BTTV_OVERLAYS = new Set([
  'SoSnowy',
  'IceCold',
  'SantaHat',
  'TopHat',
  'ReinDeer',
  'CandyCane',
  'cvMask',
  'cvHazmat',
])

export function parseBttvEmotes(value: unknown, global = false): EmoteCatalogEntry[] {
  const root = row(value)
  return (
    Array.isArray(value) ? value : [...array(root.channelEmotes), ...array(root.sharedEmotes)]
  ).flatMap((item) => {
    const emote = row(item),
      id = string(emote.id),
      name = string(emote.code)
    return id && name
      ? [
          {
            id,
            alias: name,
            name,
            provider: 'bttv' satisfies NonNullable<EmoteCatalogEntry['provider']>,
            source: global
              ? ('global' satisfies EmoteCatalogEntry['source'])
              : ('bttv' satisfies NonNullable<EmoteCatalogEntry['provider']>),
            imageUrl: `https://cdn.betterttv.net/emote/${encodeURIComponent(id)}/3x.webp`,
            animated: emote.animated === true || emote.imageType === 'gif',
            zeroWidth: BTTV_OVERLAYS.has(name),
            modifier: emote.modifier === true,
            aspectRatio: ratio(emote.width, emote.height),
          },
        ]
      : []
  })
}

export function parseFfzEmotes(value: unknown, global = false): EmoteCatalogEntry[] {
  const root = row(value),
    defaults = new Set(array(root.default_sets).map(string))
  return Object.values(row(root.sets)).flatMap((set) => {
    const data = row(set)
    if (global && !defaults.has(string(data.id))) return []
    return array(data.emoticons).flatMap((item) => {
      const emote = row(item),
        id = string(emote.id),
        name = string(emote.name),
        animated = row(emote.animated)
      const urls = Object.keys(animated).length ? animated : row(emote.urls)
      const imageUrl = https(urls['4'] ?? urls['2'] ?? urls['1'])
      return id && name && imageUrl
        ? [
            {
              id,
              alias: name,
              name,
              provider: 'ffz' satisfies NonNullable<EmoteCatalogEntry['provider']>,
              source: global
                ? ('global' satisfies EmoteCatalogEntry['source'])
                : ('ffz' satisfies NonNullable<EmoteCatalogEntry['provider']>),
              imageUrl,
              animated: Object.keys(animated).length > 0,
              zeroWidth: emote.modifier === true,
              modifier: emote.modifier === true,
              aspectRatio: ratio(emote.width, emote.height),
            },
          ]
        : []
    })
  })
}

export function parseSevenTvEmotes(
  value: unknown,
  source: 'global' | 'seventv' | 'personal' = 'seventv',
): EmoteCatalogEntry[] {
  const root = row(value)
  return array(root.emotes).flatMap((item) => {
    const active = row(item),
      data = row(active.data),
      host = row(data.host)
    const files = array(host.files).map(row)
    const file =
      files.find((f) => f.name === '2x.webp') ?? files.find((f) => f.format === 'WEBP') ?? files[0]
    const id = string(active.id),
      alias = string(active.name),
      base = https(host.url)
    if (!id || !alias || !base || !file) return []
    return [
      {
        id,
        alias,
        name: string(data.name) || alias,
        provider: 'seventv' satisfies NonNullable<EmoteCatalogEntry['provider']>,
        source,
        imageUrl: `${base}/${string(file.name)}`,
        animated: data.animated === true,
        zeroWidth: (Number(active.flags) & 1) !== 0 || (Number(data.flags) & 256) !== 0,
        aspectRatio: ratio(file.width, file.height),
      },
    ]
  })
}

export interface ProviderEmoteOptions {
  twitchUserId?: string
  sevenTV?: EmoteCatalogEntry[]
  nativeEmotes?: EmoteCatalogEntry[]
  personalUserId?: string
  preferences?: EmotePreferences
}

export function createEmoteProviderService(fetcher: ProviderFetch = fetchProviderMetadata) {
  const cache = new Map<string, { value: unknown; expires: number }>()
  const pending = new Map<string, Promise<unknown>>()
  const errors = new Map<string, string>()
  const channels = new Map<string, EmoteCatalogEntry[]>()
  let active = 0
  const waiting: Array<() => void> = []
  const request = (url: string, ttl = 300_000): Promise<unknown> => {
    const existing = cache.get(url)
    if (existing && existing.expires > Date.now()) return Promise.resolve(existing.value)
    const inflight = pending.get(url)
    if (inflight) return inflight
    if (pending.size >= 500) return Promise.resolve(null)
    const task = (async () => {
      if (active >= 6) await new Promise<void>((resolve) => waiting.push(resolve))
      else active++
      try {
        const response = await fetcher(url, { signal: AbortSignal.timeout(12_000) })
        if (response.status === 404) {
          cache.set(url, { value: null, expires: Date.now() + ttl })
          return null
        }
        if (!response.ok) throw new Error(`HTTP ${response.status}`)
        if (Number(response.headers.get('content-length')) > 8_000_000)
          throw new Error('Provider response is too large')
        const bytes = await response.arrayBuffer()
        if (bytes.byteLength > 8_000_000) throw new Error('Provider response is too large')
        const value: unknown = JSON.parse(new TextDecoder().decode(bytes))
        cache.delete(url)
        cache.set(url, { value, expires: Date.now() + ttl })
        while (cache.size > 64) deleteOldestEntry(cache)
        errors.delete(url)
        return value
      } catch (error) {
        errors.set(url, error instanceof Error ? error.message : String(error))
        while (errors.size > 30) deleteOldestEntry(errors)
        if (existing) {
          cache.set(url, { value: existing.value, expires: Date.now() + 30_000 })
          return existing.value
        }
        cache.set(url, { value: null, expires: Date.now() + 30_000 })
        return null
      } finally {
        const next = waiting.shift()
        if (next) next()
        else active--
        while (cache.size > 64) deleteOldestEntry(cache)
      }
    })().finally(() => pending.delete(url))
    pending.set(url, task)
    return task
  }
  const communityBadgeService = createCommunityBadgeService(request, {
    onConsumed: (url) => {
      cache.delete(url)
    },
  })
  const personal = async (platform: Platform, userId: string): Promise<EmoteCatalogEntry[]> => {
    if (platform === 'youtube' || !userId) return []
    const connection = row(
      await request(`https://7tv.io/v3/users/${platform}/${encodeURIComponent(userId)}`),
    )
    const set = array(row(connection.user).emote_sets)
      .map(row)
      .find((entry) => (Number(entry.flags) & 4) !== 0)
    if (!set) return []
    return parseSevenTvEmotes(
      await request(`https://7tv.io/v3/emote-sets/${encodeURIComponent(string(set.id))}`),
      'personal',
    )
  }
  const personalSet = async (setId: string): Promise<EmoteCatalogEntry[]> => {
    if (!/^[a-zA-Z0-9_-]{1,100}$/.test(setId)) throw new Error('Invalid 7TV personal emote set.')
    return parseSevenTvEmotes(
      await request(`https://7tv.io/v3/emote-sets/${encodeURIComponent(setId)}`),
      'personal',
    )
  }
  const channelSevenTv = async (platform: Platform, id: string): Promise<EmoteCatalogEntry[]> => {
    if (platform === 'youtube' || !/^\d+$/.test(id)) return []
    const connection = row(
      await request(`https://7tv.io/v3/users/${platform}/${encodeURIComponent(id)}`),
    )
    return parseSevenTvEmotes(row(connection.emote_set))
  }
  const get = async (
    platform: Platform,
    channelId: string,
    options: ProviderEmoteOptions = {},
  ): Promise<EmoteCatalogEntry[]> => {
    channelId = channelId.replace(/^#/, '').toLowerCase()
    const preferences = options.preferences ?? DEFAULT_EMOTE_PREFERENCES
    const tasks: Array<Promise<EmoteCatalogEntry[]>> = []
    if (preferences.enabled.bttv) {
      tasks.push(
        request('https://api.betterttv.net/3/cached/emotes/global', 1_800_000).then((value) =>
          parseBttvEmotes(value, true),
        ),
      )
      const id = options.twitchUserId ?? (/^\d+$/.test(channelId) ? channelId : '')
      if (platform === 'twitch' && id)
        tasks.push(
          request(`https://api.betterttv.net/3/cached/users/twitch/${encodeURIComponent(id)}`).then(
            (value) => parseBttvEmotes(value),
          ),
        )
    }
    if (preferences.enabled.ffz) {
      tasks.push(
        request('https://api.frankerfacez.com/v1/set/global', 1_800_000).then((value) =>
          parseFfzEmotes(value, true),
        ),
      )
      if (platform === 'twitch')
        tasks.push(
          request(
            `https://api.frankerfacez.com/v1/room/${/^\d+$/.test(channelId) ? 'id/' : ''}${encodeURIComponent(channelId.replace(/^#/, ''))}`,
          ).then((value) => parseFfzEmotes(value)),
        )
    }
    if (preferences.enabled.seventv) {
      tasks.push(
        request('https://7tv.io/v3/emote-sets/global', 1_800_000).then((value) =>
          parseSevenTvEmotes(value, 'global'),
        ),
      )
      if (options.sevenTV === undefined) {
        const id = options.twitchUserId ?? (/^\d+$/.test(channelId) ? channelId : '')
        if (id) tasks.push(channelSevenTv(platform, id))
      }
      if (preferences.personal && options.personalUserId)
        tasks.push(personal(platform, options.personalUserId))
    }
    const catalogs = await Promise.all(tasks)
    catalogs.push(
      options.nativeEmotes ?? [],
      (options.sevenTV ?? []).map((emote) => ({ ...emote, provider: 'seventv' })),
    )
    const merged = mergeProviderEmotes(catalogs, preferences)
    channels.set(`${platform}:${channelId}`, merged)
    if (options.twitchUserId) channels.set(`${platform}:${options.twitchUserId}`, merged)
    while (channels.size > 250) deleteOldestEntry(channels)
    return merged
  }
  const bttvBadgeIndexCache: { value: Map<string, Badge[]> | undefined; expires: number } = {
    value: undefined,
    expires: 0,
  }
  const ffzBadgeIndexCache: { value: FfzBadgeCatalog | undefined; expires: number } = {
    value: undefined,
    expires: 0,
  }

  const indexBttvBadges = (value: unknown): Map<string, Badge[]> => {
    const index = new Map<string, Badge[]>()
    for (const item of array(value)) {
      if (!isRow(item)) continue
      const providerId = string(item.providerId)
      if (!providerId) continue
      const badge = isRow(item.badge) ? item.badge : {}
      const imageUrl = https(badge.svg)
      if (!imageUrl) continue
      const entry: Badge = {
        id: `bttv:${string(badge.type)}`,
        type: 'bttv',
        text: string(badge.description),
        imageUrl,
      }
      const existing = index.get(providerId)
      if (existing) existing.push(entry)
      else index.set(providerId, [entry])
    }
    return index
  }

  const indexFfzBadges = (value: unknown): FfzBadgeCatalog => {
    const byUserId = new Map<string, Badge[]>()
    const byBadgeId = new Map<string, Badge>()
    const root = row(value)
    for (const item of array(root.badges)) {
      if (!isRow(item)) continue
      const id = string(item.id)
      if (!id) continue
      const urls = isRow(item.urls) ? item.urls : {}
      const imageUrl = https(urls['4'] ?? urls['2'] ?? item.image)
      if (!imageUrl) continue
      byBadgeId.set(id, {
        id: `ffz:${id}`,
        type: 'ffz',
        text: string(item.title),
        imageUrl,
      })
    }
    const users = isRow(root.users) ? root.users : {}
    for (const item of array(root.badges)) {
      if (!isRow(item)) continue
      const badgeId = string(item.id)
      if (!badgeId) continue
      const badge = byBadgeId.get(badgeId)
      if (!badge) continue
      for (const id of array(users[badgeId])) {
        const assignedId = string(id)
        if (!assignedId) continue
        const key = assignedId.toLowerCase()
        const existing = byUserId.get(key)
        if (existing) existing.push(badge)
        else byUserId.set(key, [badge])
      }
    }
    return { byUserId, byBadgeId }
  }

  const getBttvBadgeIndex = async (): Promise<Map<string, Badge[]>> => {
    const url = 'https://api.betterttv.net/3/cached/badges'
    const ttl = 1_800_000
    if (bttvBadgeIndexCache.value && bttvBadgeIndexCache.expires > Date.now())
      return bttvBadgeIndexCache.value
    const raw = await request(url, ttl)
    const failureCache = cache.get(url)
    cache.delete(url)
    if (raw === null) {
      const retryMs =
        failureCache?.value === null ? Math.max(30_000, failureCache.expires - Date.now()) : 30_000
      if (bttvBadgeIndexCache.value) {
        bttvBadgeIndexCache.expires = Date.now() + retryMs
        return bttvBadgeIndexCache.value
      }
      const index = new Map<string, Badge[]>()
      bttvBadgeIndexCache.value = index
      bttvBadgeIndexCache.expires = Date.now() + retryMs
      return index
    }
    const index = indexBttvBadges(raw)
    bttvBadgeIndexCache.value = index
    bttvBadgeIndexCache.expires = Date.now() + ttl
    return index
  }

  const getFfzBadgeCatalog = async (): Promise<FfzBadgeCatalog> => {
    const url = 'https://api.frankerfacez.com/v1/badges'
    const ttl = 1_800_000
    if (ffzBadgeIndexCache.value && ffzBadgeIndexCache.expires > Date.now())
      return ffzBadgeIndexCache.value
    const raw = await request(url, ttl)
    const failureCache = cache.get(url)
    cache.delete(url)
    if (raw === null) {
      const retryMs =
        failureCache?.value === null ? Math.max(30_000, failureCache.expires - Date.now()) : 30_000
      if (ffzBadgeIndexCache.value) {
        ffzBadgeIndexCache.expires = Date.now() + retryMs
        return ffzBadgeIndexCache.value
      }
      const index: FfzBadgeCatalog = { byUserId: new Map(), byBadgeId: new Map() }
      ffzBadgeIndexCache.value = index
      ffzBadgeIndexCache.expires = Date.now() + retryMs
      return index
    }
    const index = indexFfzBadges(raw)
    ffzBadgeIndexCache.value = index
    ffzBadgeIndexCache.expires = Date.now() + ttl
    return index
  }

  const badges = async (
    platform: Platform,
    userId: string,
    username?: string,
    preferences: CommunityBadgeSelection = DEFAULT_EMOTE_PREFERENCES,
  ): Promise<Badge[]> => {
    if (platform !== 'twitch' || !preferences.badges) return []
    const [bttvIndex, ffzCatalog, community] = await Promise.all([
      getBttvBadgeIndex(),
      getFfzBadgeCatalog(),
      communityBadgeService.getBadges(platform, userId, preferences),
    ])
    const result: Badge[] = [...(bttvIndex.get(userId) ?? [])]
    const seen = new Set<string>()
    for (const key of [userId.toLowerCase(), username?.toLowerCase()]) {
      if (!key) continue
      for (const badge of ffzCatalog.byUserId.get(key) ?? []) {
        if (seen.has(badge.id)) continue
        seen.add(badge.id)
        result.push(badge)
      }
    }
    result.push(...community)
    return result
  }
  const channelBadges = async (
    channelId: string,
  ): Promise<{ moderator?: Badge; vip?: Badge; users: Record<string, Badge[]> }> => {
    const [roomValue, ffzCatalog] = await Promise.all([
      request(
        `https://api.frankerfacez.com/v1/room/${/^\d+$/.test(channelId) ? 'id/' : ''}${encodeURIComponent(channelId.replace(/^#/, ''))}`,
      ),
      getFfzBadgeCatalog(),
    ])
    const roomData = row(row(roomValue).room)
    const badgeFor = (urls: unknown, role: string): Badge | undefined => {
      const data = row(urls),
        imageUrl = https(data['4'] ?? data['2'] ?? data['1'])
      return imageUrl
        ? {
            id: `ffz:${channelId}:${role}`,
            type: role,
            text: role === 'moderator' ? 'Moderator' : 'VIP',
            imageUrl,
          }
        : undefined
    }
    const users: Record<string, Badge[]> = Object.create(null)
    for (const [badgeId, ids] of Object.entries(row(roomData.user_badge_ids))) {
      const badge = ffzCatalog.byBadgeId.get(badgeId)
      if (!badge) continue
      for (const id of array(ids).map(string)) {
        users[id] ??= []
        users[id].push(badge)
      }
    }
    return {
      moderator: badgeFor(roomData.mod_urls, 'moderator'),
      vip: badgeFor(roomData.vip_badge, 'vip'),
      users,
    }
  }
  return {
    getProviderEmotes: get,
    getPersonalEmotes: personal,
    getPersonalEmoteSet: personalSet,
    getProviderBadges: badges,
    getChannelProviderBadges: channelBadges,
    getCachedProviderEmotes: (platform: Platform, channelId: string) =>
      channels.get(`${platform}:${channelId.replace(/^#/, '').toLowerCase()}`) ??
      EMPTY_CACHED_CATALOG,
    async invalidate() {
      await Promise.allSettled(pending.values())
      cache.clear()
      channels.clear()
      communityBadgeService.invalidate()
      bttvBadgeIndexCache.value = undefined
      bttvBadgeIndexCache.expires = 0
      ffzBadgeIndexCache.value = undefined
      ffzBadgeIndexCache.expires = 0
      errors.clear()
    },
    errors: () => [...errors].map(([url, error]) => ({ url, error })),
  }
}

const service = createEmoteProviderService()
export const getProviderEmotes = service.getProviderEmotes
export const getPersonalEmotes = service.getPersonalEmotes
export const getPersonalEmoteSet = service.getPersonalEmoteSet
export const getProviderBadges = service.getProviderBadges
export const getChannelProviderBadges = service.getChannelProviderBadges
export const getProviderErrors = service.errors

export const getCachedProviderEmotes = service.getCachedProviderEmotes

export const invalidateProviderEmotes = service.invalidate
