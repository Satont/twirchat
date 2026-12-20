import { TWITCH_HELIX_BASE } from '@twirchat/shared/constants'
import type { EmoteCatalogEntry } from '@twirchat/shared/protocol'
import {
  createTwitchEmoteCatalog,
  EmoteCatalogError,
  parseTwitchEmoteResponse,
  type TwitchEmoteCatalogCache,
} from '@twirchat/shared/twitch-emote-catalog'
import {
  TWITCH_LOGIN_PATTERN,
  isTwitchUserId,
  normalizeTwitchChannel,
} from '@twirchat/shared/twitch-identity'
import { z } from 'zod'

import type { CacheStore } from '../cache/store'
import { fetchTwitchHelixWithAppToken } from './app-credentials'

const CHANNEL_IDENTITY_TTL_MS = 3_600_000

const channelIdentitySchema = z.object({
  login: z.string().min(1),
  platformUserId: z.string().min(1),
})

const emoteCatalogEntrySchema = z.object({
  alias: z.string(),
  animated: z.boolean(),
  aspectRatio: z.number(),
  id: z.string(),
  imageUrl: z.string(),
  locked: z.boolean().optional(),
  modifier: z.boolean().optional(),
  name: z.string(),
  ownerAvatarUrl: z.string().optional(),
  ownerId: z.string().optional(),
  ownerName: z.string().optional(),
  provider: z.enum(['twitch', 'seventv', 'bttv', 'ffz']).optional(),
  source: z.enum(['channel', 'seventv', 'collectibles', 'global', 'bttv', 'ffz', 'personal']),
  tier: z.union([z.literal(1), z.literal(2), z.literal(3)]).optional(),
  twitchEmoteType: z.string().optional(),
  zeroWidth: z.boolean(),
}) satisfies z.ZodType<EmoteCatalogEntry>

const emoteCatalogSchema = z.array(emoteCatalogEntrySchema)

export function createEmoteCatalogService(
  appFetch: (url: string) => Promise<Response> = fetchTwitchHelixWithAppToken,
  store?: CacheStore,
) {
  const catalogCache: TwitchEmoteCatalogCache | undefined = store
    ? {
        get: (key) =>
          store.getJson(`emote-catalog:twitch:${key}`, (value) => {
            const parsed = emoteCatalogSchema.safeParse(value)
            return parsed.success ? parsed.data : undefined
          }),
        set: (key, emotes, ttlMs) => store.setJson(`emote-catalog:twitch:${key}`, emotes, ttlMs),
      }
    : undefined

  const getCatalog = createTwitchEmoteCatalog({ cache: catalogCache })
  const getTwitchEmotes = (input: { channelSlug: string; force?: boolean }) =>
    getCatalog({
      channelSlug: input.channelSlug,
      force: input.force,
      source: { kind: 'app', fetch: (path) => appFetch(`${TWITCH_HELIX_BASE}/${path}`) },
    })
  const channelIdentities = new Map<
    string,
    { value: { platformUserId: string; login: string }; expires: number }
  >()
  const identityPending = new Map<string, Promise<{ platformUserId: string; login: string }>>()
  const resolveChannel = async (
    channel: string,
  ): Promise<{ platformUserId: string; login: string }> => {
    const slug = normalizeTwitchChannel(channel)
    if (!TWITCH_LOGIN_PATTERN.test(slug)) throw new EmoteCatalogError('Invalid Twitch channel.')
    if (store) {
      const cached = await store.getJson(`emote-catalog:channel:${slug}`, (value) => {
        const parsed = channelIdentitySchema.safeParse(value)
        return parsed.success ? parsed.data : undefined
      })
      if (cached) return cached
    } else {
      const cached = channelIdentities.get(slug)
      if (cached && cached.expires > Date.now()) return cached.value
    }
    const inflight = identityPending.get(slug)
    if (inflight) return inflight
    if (identityPending.size >= 100)
      throw new EmoteCatalogError('Too many pending Twitch channel lookups.', 429)
    const task = (async () => {
      const body = await parseTwitchEmoteResponse(
        await appFetch(
          `${TWITCH_HELIX_BASE}/users?${isTwitchUserId(slug) ? 'id' : 'login'}=${encodeURIComponent(slug)}`,
        ),
      )
      const user = z
        .object({ data: z.array(z.object({ id: z.string(), login: z.string() })) })
        .parse(body).data[0]
      const value = { platformUserId: user?.id ?? '', login: user?.login ?? '' }
      if (!value.platformUserId || !value.login)
        throw new EmoteCatalogError('Twitch channel not found.', 404)
      if (store) {
        const keys = new Set([slug, value.platformUserId, value.login])
        await Promise.all(
          [...keys].map((key) =>
            store.setJson(`emote-catalog:channel:${key}`, value, CHANNEL_IDENTITY_TTL_MS),
          ),
        )
      } else {
        const entry = { value, expires: Date.now() + CHANNEL_IDENTITY_TTL_MS }
        channelIdentities.set(slug, entry)
        channelIdentities.set(value.platformUserId, entry)
        channelIdentities.set(value.login, entry)
        while (channelIdentities.size > 500) {
          const oldest = channelIdentities.keys().next()
          if (oldest.done) break
          channelIdentities.delete(oldest.value)
        }
      }
      return value
    })().finally(() => identityPending.delete(slug))
    identityPending.set(slug, task)
    return task
  }
  return { getTwitchEmotes, resolveTwitchChannel: resolveChannel }
}
