import { logger } from '@twirchat/shared/logger'
import { RedisClient } from 'bun'

const log = logger('redis-cache')

const REDIS_URL_PATTERN = /^(?:rediss?|valkeys?):\/\//i
const ERROR_LOG_INTERVAL_MS = 30_000

export interface CacheStore {
  getBytes(key: string): Promise<Uint8Array<ArrayBuffer> | null>
  setBytes(key: string, value: Uint8Array<ArrayBuffer>, ttlMs: number): Promise<void>
  getJson<T>(key: string, parse: (value: unknown) => T | undefined): Promise<T | null>
  setJson(key: string, value: unknown, ttlMs: number): Promise<void>
  close(): void
}

export interface RedisCacheOptions {
  prefix?: string
  connectionTimeoutMs?: number
}

export function isValidRedisUrl(value: string): boolean {
  if (!REDIS_URL_PATTERN.test(value)) return false
  try {
    return Boolean(new URL(value).hostname)
  } catch {
    return false
  }
}

export function createRedisCacheStore(url: string, options: RedisCacheOptions = {}): CacheStore {
  const prefix = options.prefix ?? 'twirchat:backend:'
  const client = new RedisClient(url, {
    autoReconnect: true,
    connectionTimeout: options.connectionTimeoutMs ?? 3000,
    enableOfflineQueue: false,
    maxRetries: 20,
  })

  let lastErrorLogAt = 0
  const warn = (operation: string, error: unknown) => {
    const now = Date.now()
    if (now - lastErrorLogAt < ERROR_LOG_INTERVAL_MS) return
    lastErrorLogAt = now
    log.warn('Redis cache operation failed; falling back to origin', {
      error: String(error),
      operation,
    })
  }

  let closed = false
  client.onconnect = () => {
    log.info('Connected to Redis cache')
  }
  client.onclose = (error) => {
    if (!closed && error) warn('close', error)
  }
  let initialConnect: Promise<void> | null = client
    .connect()
    .catch((error: unknown) => {
      warn('connect', error)
    })
    .finally(() => {
      initialConnect = null
    })

  const waitIfConnecting = async (): Promise<boolean> => {
    if (initialConnect) await initialConnect
    return client.connected
  }

  const fullKey = (key: string) => `${prefix}${key}`

  return {
    async getBytes(key: string): Promise<Uint8Array<ArrayBuffer> | null> {
      try {
        if (!(await waitIfConnecting())) return null
        return await client.get(fullKey(key), { buffer: true })
      } catch (error) {
        warn('getBytes', error)
        return null
      }
    },
    async setBytes(key: string, value: Uint8Array<ArrayBuffer>, ttlMs: number): Promise<void> {
      try {
        if (!(await waitIfConnecting())) return
        await client.set(fullKey(key), value, 'PX', Math.max(1, Math.round(ttlMs)))
      } catch (error) {
        warn('setBytes', error)
      }
    },
    async getJson<T>(key: string, parse: (value: unknown) => T | undefined): Promise<T | null> {
      try {
        if (!(await waitIfConnecting())) return null
        const raw = await client.get(fullKey(key))
        if (raw === null) return null
        const parsed = parse(JSON.parse(raw))
        return parsed === undefined ? null : parsed
      } catch (error) {
        warn('getJson', error)
        return null
      }
    },
    async setJson(key: string, value: unknown, ttlMs: number): Promise<void> {
      try {
        if (!(await waitIfConnecting())) return
        await client.set(fullKey(key), JSON.stringify(value), 'PX', Math.max(1, Math.round(ttlMs)))
      } catch (error) {
        warn('setJson', error)
      }
    },
    close() {
      closed = true
      client.close()
    },
  }
}

const configuredUrl = process.env.REDIS_URL?.trim()

export const sharedCacheStore: CacheStore | undefined =
  configuredUrl && isValidRedisUrl(configuredUrl) ? createRedisCacheStore(configuredUrl) : undefined

export function closeSharedCacheStore(): void {
  sharedCacheStore?.close()
}
