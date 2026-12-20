import type { SevenTVEmote } from '@twirchat/shared/protocol'

import type { CacheStore } from '../cache/store'
import type { SevenTVChannelKey } from './channel-key'
import { removeSetEmote, updateSetEmote } from './emote'

export interface EmoteSetIdentity {
  userId?: string
  platformUserId?: string
}

export type EmoteSetMeta = EmoteSetIdentity &
  ({ id: string; name: string } | { id: null; name: null })

export type CachedEmoteSet = EmoteSetMeta & {
  emotes: Map<string, SevenTVEmote>
}

export interface LoadedEmoteSetMeta {
  meta: EmoteSetMeta
  expired: boolean
}

interface CacheEntry {
  data: CachedEmoteSet
  expiresAt: number
}

export const CATALOG_TTL_MS = 5 * 60 * 1000
const STALE_RETENTION_MS = 60 * 60 * 1000
const EMOTES_TTL_BUFFER_MS = 60 * 1000

const metaKey = (key: SevenTVChannelKey) => `seventv:meta:${key}`
const emotesKey = (key: SevenTVChannelKey) => `seventv:emotes:${key}`

export function extractEmoteSetMeta(data: EmoteSetMeta): EmoteSetMeta {
  const identity: EmoteSetIdentity = {
    ...(data.userId !== undefined ? { userId: data.userId } : {}),
    ...(data.platformUserId !== undefined ? { platformUserId: data.platformUserId } : {}),
  }
  if (data.id !== null) return { ...identity, id: data.id, name: data.name }
  return { ...identity, id: null, name: null }
}

function parseSevenTVEmote(raw: string): SevenTVEmote | undefined {
  let value: unknown
  try {
    value = JSON.parse(raw)
  } catch {
    return undefined
  }
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined
  if (
    !('id' in value) ||
    !('alias' in value) ||
    !('name' in value) ||
    !('animated' in value) ||
    !('zeroWidth' in value) ||
    !('aspectRatio' in value) ||
    !('imageUrl' in value)
  ) {
    return undefined
  }
  const { id, alias, name, animated, zeroWidth, aspectRatio, imageUrl } = value
  if (
    typeof id !== 'string' ||
    typeof alias !== 'string' ||
    typeof name !== 'string' ||
    typeof animated !== 'boolean' ||
    typeof zeroWidth !== 'boolean' ||
    typeof aspectRatio !== 'number' ||
    typeof imageUrl !== 'string'
  ) {
    return undefined
  }
  return { alias, animated, aspectRatio, id, imageUrl, name, zeroWidth }
}

function parseMetaHash(raw: Record<string, string>): LoadedEmoteSetMeta | undefined {
  const expiresAt = Number(raw.expiresAt)
  if (!Number.isFinite(expiresAt)) return undefined
  const identity: EmoteSetIdentity = {
    ...(raw.userId !== undefined ? { userId: raw.userId } : {}),
    ...(raw.platformUserId !== undefined ? { platformUserId: raw.platformUserId } : {}),
  }
  if (raw.hasSet === '1') {
    if (typeof raw.id !== 'string' || raw.id.length === 0 || typeof raw.name !== 'string') {
      return undefined
    }
    return {
      expired: Date.now() > expiresAt,
      meta: { ...identity, id: raw.id, name: raw.name },
    }
  }
  if (raw.hasSet === '0') {
    return {
      expired: Date.now() > expiresAt,
      meta: { ...identity, id: null, name: null },
    }
  }
  return undefined
}

export class SevenTVCache {
  private cache = new Map<SevenTVChannelKey, CacheEntry>()

  constructor(private readonly store?: CacheStore) {}

  get usesExternalStore(): boolean {
    return this.store !== undefined
  }

  get(key: SevenTVChannelKey): CachedEmoteSet | undefined {
    // Return even if expired - caller can decide to use stale data.
    return this.cache.get(key)?.data
  }

  isExpired(key: SevenTVChannelKey): boolean {
    const entry = this.cache.get(key)
    return !entry || Date.now() > entry.expiresAt
  }

  set(key: SevenTVChannelKey, data: CachedEmoteSet, ttl = CATALOG_TTL_MS): void {
    if (this.store) return
    this.cache.set(key, {
      data,
      expiresAt: Date.now() + ttl,
    })
  }

  invalidate(key: SevenTVChannelKey): void {
    this.cache.delete(key)
    if (this.store) {
      this.store.delete(metaKey(key), emotesKey(key)).catch(() => {})
    }
  }

  invalidateAll(): void {
    this.cache.clear()
  }

  cleanup(): void {
    if (this.store) return
    const now = Date.now()
    for (const [key, entry] of this.cache) {
      if (now > entry.expiresAt) {
        this.cache.delete(key)
      }
    }
  }

  async loadMeta(key: SevenTVChannelKey): Promise<LoadedEmoteSetMeta | undefined> {
    if (!this.store) {
      const entry = this.cache.get(key)
      if (!entry) return undefined
      return {
        expired: Date.now() > entry.expiresAt,
        meta: extractEmoteSetMeta(entry.data),
      }
    }
    const raw = await this.store.hgetall(metaKey(key))
    if (!raw) return undefined
    return parseMetaHash(raw)
  }

  async loadEmotes(key: SevenTVChannelKey): Promise<SevenTVEmote[] | null> {
    if (!this.store) {
      const entry = this.cache.get(key)
      return entry ? Array.from(entry.data.emotes.values()) : []
    }
    const values = await this.store.hvals(emotesKey(key))
    if (values === null) return null
    const emotes: SevenTVEmote[] = []
    for (const raw of values) {
      const emote = parseSevenTVEmote(raw)
      if (emote) emotes.push(emote)
    }
    return emotes
  }

  async saveSnapshot(
    key: SevenTVChannelKey,
    data: CachedEmoteSet,
    ttl = CATALOG_TTL_MS,
  ): Promise<void> {
    if (!this.store) {
      this.set(key, data, ttl)
      return
    }
    const hardTtlMs = Math.max(ttl * 12, STALE_RETENTION_MS)
    const emoteFields: Record<string, string> = {}
    for (const emote of data.emotes.values()) {
      emoteFields[emote.id] = JSON.stringify(emote)
    }
    const metaFields: Record<string, string> = {
      expiresAt: String(Date.now() + ttl),
      hasSet: data.id !== null ? '1' : '0',
      ...(data.id !== null ? { id: data.id, name: data.name } : {}),
      ...(data.userId !== undefined ? { userId: data.userId } : {}),
      ...(data.platformUserId !== undefined ? { platformUserId: data.platformUserId } : {}),
    }
    // Write emotes first with a slightly longer TTL so meta never outlives its emote hash.
    await this.store.replaceHash(emotesKey(key), emoteFields, hardTtlMs + EMOTES_TTL_BUFFER_MS)
    await this.store.replaceHash(metaKey(key), metaFields, hardTtlMs)
  }

  async upsertEmote(key: SevenTVChannelKey, emote: SevenTVEmote): Promise<void> {
    if (!this.store) {
      this.cache.get(key)?.data.emotes.set(emote.alias, { ...emote })
      return
    }
    await this.store.hset(
      emotesKey(key),
      { [emote.id]: JSON.stringify(emote) },
      STALE_RETENTION_MS + EMOTES_TTL_BUFFER_MS,
    )
  }

  async removeEmote(key: SevenTVChannelKey, emoteId: string): Promise<void> {
    if (!this.store) {
      const cached = this.cache.get(key)?.data
      if (cached) removeSetEmote(cached.emotes, emoteId)
      return
    }
    await this.store.hdel(emotesKey(key), emoteId)
  }

  async renameEmote(
    key: SevenTVChannelKey,
    emoteId: string,
    alias: string,
    fallbackEmote?: SevenTVEmote,
  ): Promise<SevenTVEmote | undefined> {
    if (!this.store) {
      const cached = this.cache.get(key)?.data
      return cached ? updateSetEmote(cached.emotes, emoteId, { alias }) : undefined
    }
    const raw = await this.store.hget(emotesKey(key), emoteId)
    const existing = raw !== null ? parseSevenTVEmote(raw) : undefined
    const next = existing
      ? { ...existing, alias }
      : fallbackEmote
        ? { ...fallbackEmote, alias }
        : undefined
    if (!next) return undefined
    await this.store.hset(
      emotesKey(key),
      { [emoteId]: JSON.stringify(next) },
      STALE_RETENTION_MS + EMOTES_TTL_BUFFER_MS,
    )
    return next
  }

  async renameSet(key: SevenTVChannelKey, newName: string): Promise<void> {
    if (!this.store) {
      const cached = this.cache.get(key)?.data
      if (cached && cached.id !== null) cached.name = newName
      return
    }
    const hasSet = await this.store.hget(metaKey(key), 'hasSet')
    if (hasSet !== '1') return
    await this.store.hset(metaKey(key), { name: newName })
  }
}
