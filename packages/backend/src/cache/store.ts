import { logger } from '@twirchat/shared/logger'
import { RedisClient } from 'bun'

const log = logger('redis-cache')

const REDIS_URL_PATTERN = /^(?:rediss?|valkeys?):\/\//i
const ERROR_LOG_INTERVAL_MS = 30_000
const DEFAULT_OPERATION_TIMEOUT_MS = 1500

export interface CacheStore {
  getBytes(key: string): Promise<Uint8Array<ArrayBuffer> | null>
  setBytes(key: string, value: Uint8Array<ArrayBuffer>, ttlMs: number): Promise<void>
  getJson<T>(key: string, parse: (value: unknown) => T | undefined): Promise<T | null>
  setJson(key: string, value: unknown, ttlMs: number): Promise<void>
  delete(key: string): Promise<void>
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
    async delete(key: string): Promise<void> {
      try {
        if (!(await waitIfConnecting())) return
        await withTimeout(client.del(fullKey(key)), operationTimeoutMs, 'delete')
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
