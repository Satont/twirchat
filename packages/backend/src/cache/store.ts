import { logger } from '@twirchat/shared/logger'
import { RedisClient } from 'bun'

const log = logger('redis-cache')

const REDIS_URL_PATTERN = /^(?:rediss?|valkeys?):\/\//i
const ERROR_LOG_INTERVAL_MS = 30_000
const DEFAULT_OPERATION_TIMEOUT_MS = 1500
const HASH_CHUNK_SIZE = 250

export interface CacheStore {
  getBytes(key: string): Promise<Uint8Array<ArrayBuffer> | null>
  setBytes(key: string, value: Uint8Array<ArrayBuffer>, ttlMs: number): Promise<void>
  getJson<T>(key: string, parse: (value: unknown) => T | undefined): Promise<T | null>
  setJson(key: string, value: unknown, ttlMs: number): Promise<void>
  hget(key: string, field: string): Promise<string | null>
  hset(key: string, fields: Record<string, string>, ttlMs?: number): Promise<void>
  hdel(key: string, ...fields: string[]): Promise<void>
  hgetall(key: string): Promise<Record<string, string> | null>
  hvals(key: string): Promise<string[] | null>
  replaceHash(key: string, fields: Record<string, string>, ttlMs: number): Promise<void>
  delete(...keys: string[]): Promise<void>
  close(): void
}

export interface RedisCacheOptions {
  prefix?: string
  connectionTimeoutMs?: number
  operationTimeoutMs?: number
}

export function isValidRedisUrl(value: string): boolean {
  if (!REDIS_URL_PATTERN.test(value)) return false
  try {
    return Boolean(new URL(value).hostname)
  } catch {
    return false
  }
}

function withTimeout<T>(promise: Promise<T>, timeoutMs: number, label: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new Error(`Redis ${label} timed out after ${timeoutMs}ms`))
    }, timeoutMs)
    promise.then(
      (value) => {
        clearTimeout(timer)
        resolve(value)
      },
      (error: unknown) => {
        clearTimeout(timer)
        reject(error instanceof Error ? error : new Error(String(error)))
      },
    )
  })
}

export function createRedisCacheStore(url: string, options: RedisCacheOptions = {}): CacheStore {
  const prefix = options.prefix ?? 'twirchat:backend:'
  const operationTimeoutMs = options.operationTimeoutMs ?? DEFAULT_OPERATION_TIMEOUT_MS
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
    if (initialConnect) {
      await withTimeout(initialConnect, operationTimeoutMs, 'connect').catch((error: unknown) => {
        warn('connect', error)
      })
    }
    return client.connected
  }

  const fullKey = (key: string) => `${prefix}${key}`

  return {
    async getBytes(key: string): Promise<Uint8Array<ArrayBuffer> | null> {
      try {
        if (!(await waitIfConnecting())) return null
        return await withTimeout(
          client.get(fullKey(key), { buffer: true }),
          operationTimeoutMs,
          'getBytes',
        )
      } catch (error) {
        warn('getBytes', error)
        return null
      }
    },
    async setBytes(key: string, value: Uint8Array<ArrayBuffer>, ttlMs: number): Promise<void> {
      try {
        if (!(await waitIfConnecting())) return
        await withTimeout(
          client.set(fullKey(key), value, 'PX', Math.max(1, Math.round(ttlMs))),
          operationTimeoutMs,
          'setBytes',
        )
      } catch (error) {
        warn('setBytes', error)
      }
    },
    async getJson<T>(key: string, parse: (value: unknown) => T | undefined): Promise<T | null> {
      try {
        if (!(await waitIfConnecting())) return null
        const raw = await withTimeout(client.get(fullKey(key)), operationTimeoutMs, 'getJson')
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
        await withTimeout(
          client.set(fullKey(key), JSON.stringify(value), 'PX', Math.max(1, Math.round(ttlMs))),
          operationTimeoutMs,
          'setJson',
        )
      } catch (error) {
        warn('setJson', error)
      }
    },
    async hget(key: string, field: string): Promise<string | null> {
      try {
        if (!(await waitIfConnecting())) return null
        return await withTimeout(client.hget(fullKey(key), field), operationTimeoutMs, 'hget')
      } catch (error) {
        warn('hget', error)
        return null
      }
    },
    async hset(key: string, fields: Record<string, string>, ttlMs?: number): Promise<void> {
      if (Object.keys(fields).length === 0) return
      try {
        if (!(await waitIfConnecting())) return
        const full = fullKey(key)
        await withTimeout(client.hset(full, fields), operationTimeoutMs, 'hset')
        if (ttlMs !== undefined) {
          await withTimeout(
            client.pexpire(full, Math.max(1, Math.round(ttlMs))),
            operationTimeoutMs,
            'hset:pexpire',
          )
        }
      } catch (error) {
        warn('hset', error)
      }
    },
    async hdel(key: string, ...fields: string[]): Promise<void> {
      const [first, ...rest] = fields
      if (first === undefined) return
      try {
        if (!(await waitIfConnecting())) return
        await withTimeout(client.hdel(fullKey(key), first, ...rest), operationTimeoutMs, 'hdel')
      } catch (error) {
        warn('hdel', error)
      }
    },
    async hgetall(key: string): Promise<Record<string, string> | null> {
      try {
        if (!(await waitIfConnecting())) return null
        const result = await withTimeout(
          client.hgetall(fullKey(key)),
          operationTimeoutMs,
          'hgetall',
        )
        return Object.keys(result).length > 0 ? result : null
      } catch (error) {
        warn('hgetall', error)
        return null
      }
    },
    async hvals(key: string): Promise<string[] | null> {
      try {
        if (!(await waitIfConnecting())) return null
        return await withTimeout(client.hvals(fullKey(key)), operationTimeoutMs, 'hvals')
      } catch (error) {
        warn('hvals', error)
        return null
      }
    },
    async replaceHash(key: string, fields: Record<string, string>, ttlMs: number): Promise<void> {
      try {
        if (!(await waitIfConnecting())) return
        const target = fullKey(key)
        const entries = Object.entries(fields)
        if (entries.length === 0) {
          await withTimeout(client.del(target), operationTimeoutMs, 'replaceHash:del')
          return
        }
        const clampedTtl = Math.max(1, Math.round(ttlMs))
        const tmp = `${target}:tmp:${crypto.randomUUID()}`
        try {
          for (let index = 0; index < entries.length; index += HASH_CHUNK_SIZE) {
            const chunk: Record<string, string> = {}
            const end = Math.min(index + HASH_CHUNK_SIZE, entries.length)
            for (let cursor = index; cursor < end; cursor++) {
              const entry = entries[cursor]
              if (entry) chunk[entry[0]] = entry[1]
            }
            // eslint-disable-next-line no-await-in-loop -- Chunked writes avoid oversized Redis commands.
            await withTimeout(client.hset(tmp, chunk), operationTimeoutMs, 'replaceHash:hset')
          }
          await withTimeout(
            client.pexpire(tmp, clampedTtl),
            operationTimeoutMs,
            'replaceHash:pexpire',
          )
          await withTimeout(client.rename(tmp, target), operationTimeoutMs, 'replaceHash:rename')
        } catch (error) {
          await client.del(tmp).catch(() => {})
          throw error
        }
      } catch (error) {
        warn('replaceHash', error)
      }
    },
    async delete(...keys: string[]): Promise<void> {
      if (keys.length === 0) return
      try {
        if (!(await waitIfConnecting())) return
        await withTimeout(
          client.del(...keys.map((key) => fullKey(key))),
          operationTimeoutMs,
          'delete',
        )
      } catch (error) {
        warn('delete', error)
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
