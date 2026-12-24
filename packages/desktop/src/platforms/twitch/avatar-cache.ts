import { z } from 'zod'

import { getBackendUrl } from '../../runtime-config'
import { deleteOldestEntry } from '../../services/bounded-cache'

const MAX_TWITCH_AVATAR_CACHE_ENTRIES = 2000

interface TwitchAvatarCacheEntry {
  avatarUrl?: string
  expiresAt: number
}

export interface TwitchAvatarLookupInput {
  authorId?: string | null
}

export interface TwitchAvatarResolverDependencies {
  fetchFn?: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>
  now?: () => number
  timeoutMs?: number
}

export type TwitchAvatarResolver = (input: TwitchAvatarLookupInput) => Promise<string | undefined>

export const TWITCH_AVATAR_POSITIVE_TTL_MS = 24 * 60 * 60 * 1000
export const TWITCH_AVATAR_NEGATIVE_TTL_MS = 10 * 60 * 1000
export const TWITCH_AVATAR_FETCH_TIMEOUT_MS = 3000

function getCacheKey(authorId?: string | null): string | undefined {
  if (!authorId) {
    return undefined
  }

  return `twitch:${authorId}`
}

function normalizeAvatarUrl(value?: string | null): string | undefined {
  if (typeof value !== 'string') {
    return undefined
  }

  const normalized = value.trim()
  return normalized.length > 0 ? normalized : undefined
}

function getEndpoint(userId: string): string {
  return `${getBackendUrl()}/api/twitch/user?userId=${encodeURIComponent(userId)}`
}

export function createTwitchAvatarResolver({
  fetchFn = fetch,
  now = () => Date.now(),
  timeoutMs = TWITCH_AVATAR_FETCH_TIMEOUT_MS,
}: TwitchAvatarResolverDependencies = {}): TwitchAvatarResolver {
  const cache = new Map<string, TwitchAvatarCacheEntry>()
  const inFlight = new Map<string, Promise<string | undefined>>()

  const remember = (key: string, entry: TwitchAvatarCacheEntry) => {
    cache.delete(key)
    cache.set(key, entry)
    while (cache.size > MAX_TWITCH_AVATAR_CACHE_ENTRIES) deleteOldestEntry(cache)
  }

  return async ({ authorId }: TwitchAvatarLookupInput) => {
    const cacheKey = getCacheKey(authorId)
    if (!cacheKey || !authorId) {
      return undefined
    }

    const cached = cache.get(cacheKey)
    const currentTime = now()
    if (cached && cached.expiresAt > currentTime) {
      cache.delete(cacheKey)
      cache.set(cacheKey, cached)
      return cached.avatarUrl
    }

    const pending = inFlight.get(cacheKey)
    if (pending) {
      return pending
    }

    const request = (async () => {
      try {
        const response = await fetchFn(getEndpoint(authorId), {
          signal: AbortSignal.timeout(timeoutMs),
        })

        if (!response.ok) {
          remember(cacheKey, { expiresAt: now() + TWITCH_AVATAR_NEGATIVE_TTL_MS })
          return undefined
        }

        const body = z
          .object({
            user: z
              .object({ profile_image_url: z.union([z.string(), z.null()]).optional() })
              .optional(),
          })
          .parse(await response.json())
        const avatarUrl = normalizeAvatarUrl(body.user?.profile_image_url)

        remember(cacheKey, {
          avatarUrl,
          expiresAt:
            now() + (avatarUrl ? TWITCH_AVATAR_POSITIVE_TTL_MS : TWITCH_AVATAR_NEGATIVE_TTL_MS),
        })

        return avatarUrl
      } catch {
        remember(cacheKey, { expiresAt: now() + TWITCH_AVATAR_NEGATIVE_TTL_MS })
        return undefined
      } finally {
        inFlight.delete(cacheKey)
      }
    })()

    inFlight.set(cacheKey, request)
    return request
  }
}

export const resolveTwitchAvatarUrl = createTwitchAvatarResolver()
