import { z } from 'zod'

import { deleteOldestEntry } from '../../services/bounded-cache'

const MAX_KICK_AVATAR_CACHE_ENTRIES = 2000

interface KickAvatarCacheEntry {
  avatarUrl?: string
  expiresAt: number
}

export interface KickAvatarLookupInput {
  authorId?: string | null
  lookupSource?: 'slug' | 'username'
  profilePicture?: string | null
  slugOrUsername?: string | null
}

export interface KickAvatarResolverDependencies {
  fetchFn?: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>
  now?: () => number
  timeoutMs?: number
}

export type KickAvatarResolver = (input: KickAvatarLookupInput) => Promise<string | undefined>

export const KICK_AVATAR_POSITIVE_TTL_MS = 24 * 60 * 60 * 1000
export const KICK_AVATAR_NEGATIVE_TTL_MS = 10 * 60 * 1000
export const KICK_AVATAR_FETCH_TIMEOUT_MS = 3000

function normalizeAvatarUrl(value?: string | null): string | undefined {
  if (typeof value !== 'string') {
    return undefined
  }

  const normalized = value.trim()
  return normalized.length > 0 ? normalized : undefined
}

function normalizeSlugOrUsername(value?: string | null): string | undefined {
  if (typeof value !== 'string') {
    return undefined
  }

  const normalized = value.trim()
  return normalized.length > 0 ? normalized : undefined
}

function getCacheKey(authorId?: string | null): string | undefined {
  if (!authorId) {
    return undefined
  }

  return `kick:${authorId}`
}

function getEndpoint(slugOrUsername: string): string {
  return `https://kick.com/api/v2/channels/${encodeURIComponent(slugOrUsername)}/`
}

function shouldNegativeCache({
  lookupSource,
  responseStatus,
  timedOut,
}: {
  lookupSource: KickAvatarLookupInput['lookupSource']
  responseStatus?: number
  timedOut?: boolean
}): boolean {
  if (lookupSource !== 'slug') {
    return false
  }

  if (timedOut) {
    return false
  }

  if (responseStatus === undefined) {
    return false
  }

  return responseStatus === 200 || responseStatus === 404
}

export function createKickAvatarResolver({
  fetchFn = fetch,
  now = () => Date.now(),
  timeoutMs = KICK_AVATAR_FETCH_TIMEOUT_MS,
}: KickAvatarResolverDependencies = {}): KickAvatarResolver {
  const cache = new Map<string, KickAvatarCacheEntry>()
  const inFlight = new Map<string, Promise<string | undefined>>()

  const remember = (key: string, entry: KickAvatarCacheEntry) => {
    cache.delete(key)
    cache.set(key, entry)
    while (cache.size > MAX_KICK_AVATAR_CACHE_ENTRIES) deleteOldestEntry(cache)
  }

  return async ({
    authorId,
    lookupSource = 'slug',
    profilePicture,
    slugOrUsername,
  }: KickAvatarLookupInput) => {
    const immediateAvatar = normalizeAvatarUrl(profilePicture)
    const cacheKey = getCacheKey(authorId)

    if (immediateAvatar) {
      if (cacheKey) {
        remember(cacheKey, {
          avatarUrl: immediateAvatar,
          expiresAt: now() + KICK_AVATAR_POSITIVE_TTL_MS,
        })
      }

      return immediateAvatar
    }

    if (!cacheKey) {
      return undefined
    }

    const cached = cache.get(cacheKey)
    const currentTime = now()
    if (cached && cached.expiresAt > currentTime) {
      cache.delete(cacheKey)
      cache.set(cacheKey, cached)
      return cached.avatarUrl
    }

    const lookupKey = normalizeSlugOrUsername(slugOrUsername)
    if (!lookupKey) {
      return undefined
    }

    const pending = inFlight.get(cacheKey)
    if (pending) {
      return pending
    }

    const request = (async () => {
      try {
        const response = await fetchFn(getEndpoint(lookupKey), {
          signal: AbortSignal.timeout(timeoutMs),
        })
        if (!response.ok) {
          if (shouldNegativeCache({ lookupSource, responseStatus: response.status })) {
            remember(cacheKey, { expiresAt: now() + KICK_AVATAR_NEGATIVE_TTL_MS })
          }

          return undefined
        }

        const body = z
          .object({
            user: z.object({ profile_pic: z.union([z.string(), z.null()]).optional() }).optional(),
          })
          .parse(await response.json())

        const avatarUrl = normalizeAvatarUrl(body.user?.profile_pic)
        if (avatarUrl) {
          remember(cacheKey, {
            avatarUrl,
            expiresAt: now() + KICK_AVATAR_POSITIVE_TTL_MS,
          })
          return avatarUrl
        }

        if (shouldNegativeCache({ lookupSource, responseStatus: response.status })) {
          remember(cacheKey, { expiresAt: now() + KICK_AVATAR_NEGATIVE_TTL_MS })
        }

        return undefined
      } catch (error) {
        const timedOut = error instanceof Error && error.name === 'TimeoutError'
        if (shouldNegativeCache({ lookupSource, timedOut })) {
          remember(cacheKey, { expiresAt: now() + KICK_AVATAR_NEGATIVE_TTL_MS })
        }

        return undefined
      } finally {
        inFlight.delete(cacheKey)
      }
    })()

    inFlight.set(cacheKey, request)
    return request
  }
}

export const resolveKickAvatarUrl = createKickAvatarResolver()
