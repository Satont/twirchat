import type { EmoteCatalogEntry } from './protocol'
import { isTwitchUserId, normalizeTwitchChannel } from './twitch-identity'

export class EmoteCatalogError extends Error {
  constructor(
    message: string,
    readonly status = 400,
  ) {
    super(message)
  }
}

type CatalogSource =
  | { kind: 'app'; fetch(path: string): Promise<Response> }
  | { kind: 'user'; fetch(path: string): Promise<Response>; cacheKey: string; userId: string }

type Row = Record<string, unknown>
function isRow(value: unknown): value is Row {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}
function row(value: unknown): Row {
  return isRow(value) ? value : {}
}
const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : [])
const string = (value: unknown): string => (typeof value === 'string' ? value : '')

export function parseTwitchEmoteCatalog(
  value: unknown,
  source: EmoteCatalogEntry['source'],
  channelId?: string,
  /**
   * Emote IDs the signed-in user can use. When provided, restricted channel
   * emotes outside the set are marked locked; omit while access is unknown.
   */
  availableEmoteIds?: ReadonlySet<string>,
  ownerNames?: ReadonlyMap<string, string>,
  ownerAvatars?: ReadonlyMap<string, string>,
): EmoteCatalogEntry[] {
  const body = row(value),
    template = string(body.template)
  return list(body.data).flatMap((item) => {
    const emote = row(item),
      id = string(emote.id),
      name = string(emote.name)
    if (!id || !name) return []
    const formats = list(emote.format),
      scales = list(emote.scale),
      themes = list(emote.theme_mode)
    const animated = formats.includes('animated')
    const emoteType = string(emote.emote_type)
    const locked =
      source === 'channel' &&
      emoteType === 'subscriptions' &&
      availableEmoteIds !== undefined &&
      !availableEmoteIds.has(id)
    // Extract tier from Twitch API (values: '1000', '2000', '3000')
    const tierStr = string(emote.tier)
    const tier =
      tierStr === '1000' ? 1 : tierStr === '2000' ? 2 : tierStr === '3000' ? 3 : undefined
    const replacements: Record<string, string> = {
      id,
      format: animated ? 'animated' : 'static',
      scale: scales.includes('3.0') ? '3.0' : string(scales.at(-1)) || '1.0',
      theme_mode: themes.includes('dark') ? 'dark' : string(themes[0]) || 'dark',
    }
    const images = row(emote.images)
    const imageUrl = template
      ? template.replace(/\{\{(id|format|scale|theme_mode)\}\}/g, (_match, key: string) =>
          encodeURIComponent(replacements[key] ?? ''),
        )
      : string(images.image_url_4x ?? images.image_url_2x ?? images.image_url_1x)
    if (!/^https:\/\//i.test(imageUrl)) return []
    const ownerId = string(emote.owner_id)
    const normalizedType = emoteType.toLowerCase()
    let group = source
    if (source === 'collectibles') {
      if (['globals', 'smilies'].includes(emoteType)) group = 'global'
      else if (channelId && emote.owner_id === channelId) group = 'channel'
    }
    const ownerName = ownerId ? ownerNames?.get(ownerId) : undefined
    const ownerAvatarUrl = ownerId ? ownerAvatars?.get(ownerId) : undefined
    const isEventCollectible =
      normalizedType === 'hypetrain' ||
      normalizedType === 'limitedtime' ||
      normalizedType === 'owl2019'
    const channelOwnedCollectible = group === 'collectibles' && ownerId && !isEventCollectible
    return [
      {
        id,
        alias: name,
        name,
        imageUrl,
        provider: 'twitch',
        source: group,
        animated,
        zeroWidth: false,
        aspectRatio: 1,
        ...(locked ? { locked: true } : {}),
        ...(tier ? { tier } : {}),
        ...(channelOwnedCollectible ? { ownerId } : {}),
        ...(channelOwnedCollectible && ownerName ? { ownerName } : {}),
        ...(channelOwnedCollectible && ownerAvatarUrl ? { ownerAvatarUrl } : {}),
        ...(emoteType ? { twitchEmoteType: emoteType } : {}),
      },
    ]
  })
}

export async function parseTwitchEmoteResponse(response: Response): Promise<Row> {
  if (!response.ok)
    throw new EmoteCatalogError(
      `Twitch emotes: HTTP ${response.status}.`,
      response.status === 401 || response.status === 403 ? response.status : 502,
    )
  const bytes = await response.arrayBuffer()
  if (bytes.byteLength > 4_000_000)
    throw new EmoteCatalogError('Twitch emote response is too large.', 502)
  try {
    return row(JSON.parse(new TextDecoder().decode(bytes)))
  } catch {
    throw new EmoteCatalogError('Twitch returned an invalid emote response.', 502)
  }
}

export interface TwitchEmoteCatalogCache {
  get(key: string): Promise<EmoteCatalogEntry[] | null>
  set(key: string, emotes: EmoteCatalogEntry[], ttlMs: number): Promise<void>
}

export interface CreateTwitchEmoteCatalogOptions {
  cache?: TwitchEmoteCatalogCache
}

export function createTwitchEmoteCatalog(options?: CreateTwitchEmoteCatalogOptions) {
  const externalCache = options?.cache
  const catalogs = new Map<string, { expires: number; emotes: EmoteCatalogEntry[] }>()
  const pending = new Map<string, Promise<EmoteCatalogEntry[]>>()
  const forcedPending = new Set<string>()
  const get = async (input: {
    channelSlug: string
    source: CatalogSource
    force?: boolean
  }): Promise<EmoteCatalogEntry[]> => {
    const channel = normalizeTwitchChannel(input.channelSlug)
    if (channel && !/^[a-z0-9_]{1,30}$/.test(channel))
      throw new EmoteCatalogError('Enter a valid Twitch channel name or ID.')
    const { source } = input
    const cacheKey = `${source.kind === 'user' ? source.cacheKey : 'anonymous'}:${channel}`
    if (!input.force) {
      if (externalCache) {
        const cached = await externalCache.get(cacheKey)
        if (cached) return cached
      } else {
        const cached = catalogs.get(cacheKey)
        if (cached && cached.expires > Date.now()) return cached.emotes
      }
    }
    const inflight = pending.get(cacheKey)
    if (inflight)
      return input.force && !forcedPending.has(cacheKey)
        ? inflight.then(() => get(input))
        : inflight
    if (input.force) forcedPending.add(cacheKey)
    const request = async (path: string, params?: Record<string, string>): Promise<Row> => {
      const query = params ? `?${new URLSearchParams(params)}` : ''
      const response = await source.fetch(`${path}${query}`)
      return parseTwitchEmoteResponse(response)
    }
    const task = (async () => {
      let channelId: string = isTwitchUserId(channel) ? channel : ''
      if (channel && !channelId)
        channelId = string(row(list((await request('users', { login: channel })).data)[0]).id)
      if (channel && !channelId) throw new EmoteCatalogError('Twitch channel was not found.', 404)
      const userEmotes = async (): Promise<EmoteCatalogEntry[]> => {
        if (source.kind !== 'user') return []
        const emotes: EmoteCatalogEntry[] = [],
          cursors = new Set<string>()
        let after = ''
        for (let page = 0; page < 100; page++) {
          // Twitch cursors must be traversed serially.
          // eslint-disable-next-line no-await-in-loop
          const body = await request('chat/emotes/user', {
            user_id: source.userId,
            ...(channelId ? { broadcaster_id: channelId } : {}),
            ...(after ? { after } : {}),
          })
          emotes.push(...parseTwitchEmoteCatalog(body, 'collectibles', channelId))
          after = string(row(body.pagination).cursor)
          if (!after) return emotes
          if (cursors.has(after))
            throw new EmoteCatalogError('Twitch repeated an emote page cursor.', 502)
          cursors.add(after)
          if (emotes.length > 20_000)
            throw new EmoteCatalogError('Twitch user emote catalog is too large.', 502)
        }
        throw new EmoteCatalogError('Twitch emote pagination did not finish.', 502)
      }
      const [globalBody, localBody, user] = await Promise.all([
        request('chat/emotes/global'),
        channelId
          ? request('chat/emotes', { broadcaster_id: channelId })
          : Promise.resolve(undefined),
        userEmotes(),
      ])
      const ownerIds = [
        ...new Set(
          user.flatMap((emote) =>
            emote.source === 'collectibles' && emote.ownerId ? [emote.ownerId] : [],
          ),
        ),
      ]
      const ownerNames = new Map<string, string>()
      const ownerAvatars = new Map<string, string>()
      for (let index = 0; index < ownerIds.length; index += 100) {
        const chunk = ownerIds.slice(index, index + 100)
        try {
          const params = new URLSearchParams()
          for (const id of chunk) params.append('id', id)
          const response = await source.fetch(`users?${params}`)
          const body = await parseTwitchEmoteResponse(response)
          for (const item of list(body.data)) {
            const userRow = row(item)
            const id = string(userRow.id)
            const name = string(userRow.display_name) || string(userRow.login)
            const avatar = string(userRow.profile_image_url)
            if (id && name) ownerNames.set(id, name)
            if (id && /^https?:\/\//i.test(avatar)) ownerAvatars.set(id, avatar)
          }
        } catch {
          // Owner labels are cosmetic; keep IDs as a fallback.
        }
      }
      const namedUser =
        ownerNames.size || ownerAvatars.size
          ? user.map((emote) => {
              const ownerName = emote.ownerId ? ownerNames.get(emote.ownerId) : undefined
              const ownerAvatarUrl = emote.ownerId ? ownerAvatars.get(emote.ownerId) : undefined
              return ownerName || ownerAvatarUrl
                ? {
                    ...emote,
                    ...(ownerName ? { ownerName } : {}),
                    ...(ownerAvatarUrl ? { ownerAvatarUrl } : {}),
                  }
                : emote
            })
          : user
      const availableEmoteIds =
        source.kind === 'user' && source.userId !== channelId
          ? new Set(namedUser.map((emote) => emote.id))
          : undefined
      const local = localBody
        ? parseTwitchEmoteCatalog(localBody, 'channel', channelId, availableEmoteIds)
        : []
      const localById = new Map(local.map((emote) => [emote.id, emote]))
      const mergedUser = namedUser.map((emote) => {
        if (emote.source !== 'channel' || emote.tier !== undefined) return emote
        const match = localById.get(emote.id)
        return match?.tier ? { ...emote, tier: match.tier } : emote
      })
      const globals = parseTwitchEmoteCatalog(globalBody, 'global')
      const aliases = new Map<string, EmoteCatalogEntry>()
      for (const emote of [...mergedUser, ...local, ...globals])
        if (!aliases.has(emote.alias)) aliases.set(emote.alias, emote)
      const emotes = [...aliases.values()]
      if (externalCache) {
        await externalCache.set(cacheKey, emotes, 300_000)
      } else {
        catalogs.set(cacheKey, { emotes, expires: Date.now() + 300_000 })
        while (catalogs.size > 100) {
          const oldest = catalogs.keys().next()
          if (oldest.done) break
          catalogs.delete(oldest.value)
        }
      }
      return emotes
    })().finally(() => {
      pending.delete(cacheKey)
      forcedPending.delete(cacheKey)
    })
    pending.set(cacheKey, task)
    return task
  }
  return get
}
