import { logger } from '@twirchat/shared/logger'

import type { CacheStore } from '../cache/store'

const log = logger('stale-cache')

const MIN_STALE_STORE_TTL_MS = 24 * 60 * 60 * 1000

interface Entry<T> {
  value: T
  expiresAt: number
}

export interface StaleCacheOptions<T> {
  name: string
  ttlMs: number
  /** How long a stale value is served after a failed reload before the next attempt. */
  retryMs: number
  maxEntries: number
  load(key: string): Promise<T>
  now?: () => number
  store?: CacheStore
  parse?: (value: unknown) => T | undefined
}

function parseEnvelope<T>(
  raw: unknown,
  parseValue: (value: unknown) => T | undefined,
): Entry<T> | undefined {
  if (typeof raw !== 'object' || raw === null || !('expiresAt' in raw) || !('value' in raw)) {
    return undefined
  }
  if (typeof raw.expiresAt !== 'number' || !Number.isFinite(raw.expiresAt)) return undefined
  const value = parseValue(raw.value)
  if (value === undefined) return undefined
  return { expiresAt: raw.expiresAt, value }
}

/**
 * Bounded LRU cache (or Redis-backed cache when `store` + `parse` are provided) that shares
 * in-flight loads and keeps serving the last good value while reloads fail, so an upstream
 * outage does not turn into errors for every caller.
 */
export function createStaleCache<T>(options: StaleCacheOptions<T>) {
  const now = options.now ?? Date.now
  const entries = new Map<string, Entry<T>>()
  const pending = new Map<string, Promise<T>>()
  const store = options.store
  const parseValue = options.parse
  const remoteTtlMs = Math.max(options.ttlMs * 6, MIN_STALE_STORE_TTL_MS)

  const remoteKey = (key: string) => `stale:${options.name}:${key}`

  const readEntry = async (key: string): Promise<Entry<T> | undefined> => {
    if (store && parseValue) {
      const entry = await store.getJson(remoteKey(key), (raw) => parseEnvelope(raw, parseValue))
      return entry ?? undefined
    }
    const entry = entries.get(key)
    if (entry && entry.expiresAt > now()) {
      entries.delete(key)
      entries.set(key, entry)
    }
    return entry
  }

  const writeEntry = async (key: string, value: T, ttlMs: number): Promise<void> => {
    const entry: Entry<T> = { expiresAt: now() + ttlMs, value }
    if (store && parseValue) {
      await store.setJson(remoteKey(key), entry, remoteTtlMs)
      return
    }
    entries.delete(key)
    entries.set(key, entry)
    while (entries.size > options.maxEntries) {
      const oldest = entries.keys().next().value
      if (oldest === undefined) break
      entries.delete(oldest)
    }
  }

  const reload = async (key: string, stale?: Entry<T>): Promise<T> => {
    try {
      const value = await options.load(key)
      await writeEntry(key, value, options.ttlMs)
      return value
    } catch (error) {
      const fallback = stale ?? (store && parseValue ? undefined : entries.get(key))
      if (!fallback) throw error
      log.warn('Serving stale entry after reload failure', {
        cache: options.name,
        key,
        error: String(error),
      })
      await writeEntry(key, fallback.value, options.retryMs)
      return fallback.value
    }
  }

  return {
    async get(key: string): Promise<T> {
      const entry = await readEntry(key)
      if (entry && entry.expiresAt > now()) {
        return entry.value
      }
      const existing = pending.get(key)
      if (existing) return existing
      const result = reload(key, entry).finally(() => pending.delete(key))
      pending.set(key, result)
      return result
    },
  }
}
