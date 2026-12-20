import {
  providerImageSource,
  providerMetadataTarget,
  SEVENTV_COSMETICS_INVENTORY_QUERY,
  SEVENTV_COSMETICS_QUERY,
} from '@twirchat/shared/emote-proxy'
import { z } from 'zod'

import { sharedCacheStore, type CacheStore } from '../cache/store'

export class ProviderRelayError extends Error {
  constructor(
    message: string,
    readonly status = 400,
  ) {
    super(message)
  }
}

interface CachedResponse {
  key: string
  version: number
  bytes: Uint8Array<ArrayBuffer>
  gzipped: boolean
  contentType: string
  status: number
  expires: number
}
interface Waiter {
  start(): void
}
interface ProviderRelayOptions {
  fetch?: (url: string, init?: RequestInit) => Promise<Response>
  now?: () => number
  store?: CacheStore
  maxBytes?: number
  maxEntries?: number
  imageBytes?: number
  maxCachedImageBytes?: number
  maxRedisImageBytes?: number
  maxRedisImageEntries?: number
  metadataBytes?: number
  timeoutMs?: number
  maxConcurrent?: number
  maxPending?: number
}
interface MetadataRequestOptions {
  acceptGzip?: boolean
}
interface ImageCacheCapture {
  maxBytes: number
  onComplete(bytes: Uint8Array<ArrayBuffer>): void
}
interface DecodedRelayEntry {
  status: number
  contentType: string
  gzipped: boolean
  bytes: Uint8Array<ArrayBuffer>
}

const GZIP_THRESHOLD_BYTES = 1024
const DEFAULT_MAX_CACHED_IMAGE_BYTES = 4 * 1024 * 1024
const DEFAULT_MAX_REDIS_IMAGE_BYTES = 128 * 1024 * 1024
const DEFAULT_MAX_REDIS_IMAGE_ENTRIES = 2048
const IMAGE_TTL_MS = 86_400_000
const CATALOG_TTL_MS = 300_000
const COSMETICS_TTL_MS = 60_000
const NEGATIVE_TTL_MS = 30_000

const relayEnvelopeHeaderSchema = z.strictObject({
  g: z.boolean(),
  s: z.number().int().min(100).max(599),
  t: z.string().max(256),
})

const identifier = z.string().regex(/^[A-Za-z0-9_-]{1,100}$/)
const cosmeticsSchema = z.strictObject({
  query: z.union([
    z.literal(SEVENTV_COSMETICS_QUERY),
    z.literal(SEVENTV_COSMETICS_INVENTORY_QUERY),
  ]),
  variables: z.strictObject({
    platform: z.enum(['TWITCH', 'KICK']),
    platformId: identifier,
  }),
})
const presenceSchema = z.strictObject({
  kind: z.literal(1),
  data: z.strictObject({ id: identifier, platform: z.enum(['TWITCH', 'KICK']) }),
})

const encoder = new TextEncoder()
const decoder = new TextDecoder()

function encodeRelayEntry(entry: DecodedRelayEntry): Uint8Array<ArrayBuffer> {
  const headerBytes = encoder.encode(
    JSON.stringify({ g: entry.gzipped, s: entry.status, t: entry.contentType }),
  )
  const out = new Uint8Array(4 + headerBytes.byteLength + entry.bytes.byteLength)
  new DataView(out.buffer).setUint32(0, headerBytes.byteLength, false)
  out.set(headerBytes, 4)
  out.set(entry.bytes, 4 + headerBytes.byteLength)
  return out
}

function decodeRelayEntry(raw: Uint8Array<ArrayBuffer>): DecodedRelayEntry | null {
  if (raw.byteLength < 4) return null
  const headerLength = new DataView(raw.buffer, raw.byteOffset, raw.byteLength).getUint32(0, false)
  if (headerLength === 0 || 4 + headerLength > raw.byteLength) return null
  let parsedJson: unknown
  try {
    parsedJson = JSON.parse(decoder.decode(raw.subarray(4, 4 + headerLength)))
  } catch {
    return null
  }
  const parsed = relayEnvelopeHeaderSchema.safeParse(parsedJson)
  if (!parsed.success) return null
  const payload = raw.slice(4 + headerLength)
  return {
    bytes: payload,
    contentType: parsed.data.t,
    gzipped: parsed.data.g,
    status: parsed.data.s,
  }
}

function looksLikeJsonDocument(data: Uint8Array, contentType: string): boolean {
  if (/^\s*text\/html\b/i.test(contentType)) return false
  let start = 0
  if (data.length >= 3 && data[0] === 0xef && data[1] === 0xbb && data[2] === 0xbf) start = 3
  while (start < data.length) {
    const byte = data[start]
    if (byte !== 0x20 && byte !== 0x09 && byte !== 0x0a && byte !== 0x0d) break
    start++
  }
  if (start >= data.length) return false
  const first = data[start]
  if (first !== 0x7b && first !== 0x5b) return false
  let end = data.length - 1
  while (end >= start) {
    const byte = data[end]
    if (byte !== 0x20 && byte !== 0x09 && byte !== 0x0a && byte !== 0x0d) break
    end--
  }
  return first === 0x7b ? data[end] === 0x7d : data[end] === 0x5d
}

function concatChunks(chunks: Uint8Array[], totalBytes: number): Uint8Array<ArrayBuffer> {
  const result = new Uint8Array(totalBytes)
  let offset = 0
  for (const chunk of chunks) {
    result.set(chunk, offset)
    offset += chunk.byteLength
  }
  return result
}

function createLimitedImageStream(
  body: ReadableStream<Uint8Array>,
  limit: number,
  onDone: () => void,
  capture?: ImageCacheCapture,
): ReadableStream<Uint8Array> {
  const reader = body.getReader()
  let size = 0
  let finished = false
  let captured: Uint8Array[] | null = capture ? [] : null
  const finish = () => {
    if (finished) return
    finished = true
    reader.releaseLock()
    onDone()
  }
  return new ReadableStream<Uint8Array>({
    async pull(controller) {
      try {
        const chunk = await reader.read()
        if (chunk.done) {
          const chunksToSave = captured
          captured = null
          finish()
          controller.close()
          if (capture && chunksToSave) {
            capture.onComplete(concatChunks(chunksToSave, size))
          }
          return
        }
        size += chunk.value.byteLength
        if (size > limit) {
          captured = null
          await reader.cancel().catch(() => {})
          finish()
          controller.error(new ProviderRelayError('Provider response is too large.', 413))
          return
        }
        if (captured && capture) {
          if (size <= capture.maxBytes) {
            captured.push(chunk.value)
          } else {
            captured = null
          }
        }
        controller.enqueue(chunk.value)
      } catch (error) {
        captured = null
        await reader.cancel().catch(() => {})
        finish()
        controller.error(error)
      }
    },
    async cancel(reason) {
      captured = null
      await reader.cancel(reason).catch(() => {})
      finish()
    },
  })
}

export async function readRelayBody(
  request: Pick<Request, 'body' | 'headers'>,
  limit: number,
): Promise<Uint8Array<ArrayBuffer>> {
  if (Number(request.headers.get('content-length')) > limit)
    throw new ProviderRelayError('Provider request is too large.', 413)
  const reader = request.body?.getReader()
  if (!reader) return new Uint8Array(0)
  const chunks: Uint8Array[] = []
  let size = 0
  try {
    while (true) {
      // Enforce the byte limit while reading, including chunked bodies.
      // eslint-disable-next-line no-await-in-loop
      const chunk = await reader.read()
      if (chunk.done) break
      size += chunk.value.byteLength
      if (size > limit) throw new ProviderRelayError('Provider response is too large.', 413)
      chunks.push(chunk.value)
    }
    return concatChunks(chunks, size)
  } finally {
    await reader.cancel().catch(() => {})
    reader.releaseLock()
  }
}

export function createProviderRelay(options: ProviderRelayOptions = {}) {
  const fetcher = options.fetch ?? ((url, init) => fetch(url, init))
  const now = options.now ?? Date.now
  const store = options.store
  const cache = new Map<string, CachedResponse>()
  let order: Array<{ key: string; version: number }> = []
  const pending = new Map<string, Promise<DecodedRelayEntry>>()
  const waiting: Waiter[] = []
  const maxBytes = options.maxBytes ?? 16 * 1024 * 1024
  const maxEntries = options.maxEntries ?? 512
  const maxConcurrent = options.maxConcurrent ?? 8
  const maxPending = options.maxPending ?? 128
  const maxCachedImageBytes = options.maxCachedImageBytes ?? DEFAULT_MAX_CACHED_IMAGE_BYTES
  const maxRedisImageBytes = options.maxRedisImageBytes ?? DEFAULT_MAX_REDIS_IMAGE_BYTES
  const maxRedisImageEntries = options.maxRedisImageEntries ?? DEFAULT_MAX_REDIS_IMAGE_ENTRIES
  const redisImages = new Map<string, { size: number; version: number }>()
  let redisImageOrder: Array<{ key: string; version: number }> = []
  let redisImageBytes = 0
  let bytes = 0
  let version = 0
  let active = 0
  let pendingImages = 0

  const trackRedisImage = (redisKey: string, size: number) => {
    if (!store) return
    const previous = redisImages.get(redisKey)
    if (previous) redisImageBytes -= previous.size
    const nextVersion = ++version
    redisImages.set(redisKey, { size, version: nextVersion })
    redisImageBytes += size
    redisImageOrder.push({ key: redisKey, version: nextVersion })
    while (redisImages.size > maxRedisImageEntries || redisImageBytes > maxRedisImageBytes) {
      const oldest = redisImageOrder.shift()
      if (!oldest) break
      const existing = redisImages.get(oldest.key)
      if (existing?.version === oldest.version) {
        redisImages.delete(oldest.key)
        redisImageBytes -= existing.size
        store.delete(oldest.key).catch(() => {})
      }
    }
    if (redisImageOrder.length > maxRedisImageEntries * 2) {
      redisImageOrder = redisImageOrder.filter(
        (item) => redisImages.get(item.key)?.version === item.version,
      )
    }
  }

  const rememberLocal = (entry: CachedResponse) => {
    if (entry.bytes.byteLength > maxBytes) return
    const previous = cache.get(entry.key)
    if (previous) bytes -= previous.bytes.byteLength
    cache.set(entry.key, entry)
    bytes += entry.bytes.byteLength
    order.push({ key: entry.key, version: entry.version })
    while (cache.size > maxEntries || bytes > maxBytes) {
      const oldest = order.shift()
      if (!oldest) break
      const existing = cache.get(oldest.key)
      if (existing?.version === oldest.version) {
        cache.delete(oldest.key)
        bytes -= existing.bytes.byteLength
      }
    }
    if (order.length > maxEntries * 2)
      order = order.filter((item) => cache.get(item.key)?.version === item.version)
  }

  const acquire = (signal: AbortSignal): Promise<void> => {
    if (signal.aborted)
      return Promise.reject(new ProviderRelayError('Provider request timed out.', 504))
    if (active < maxConcurrent) {
      active++
      return Promise.resolve()
    }
    return new Promise<void>((resolve, reject) => {
      const abort = () => {
        const index = waiting.indexOf(waiter)
        if (index >= 0) waiting.splice(index, 1)
        reject(new ProviderRelayError('Provider request timed out.', 504))
      }
      const waiter: Waiter = {
        start() {
          signal.removeEventListener('abort', abort)
          resolve()
        },
      }
      signal.addEventListener('abort', abort, { once: true })
      waiting.push(waiter)
    })
  }
  const release = () => {
    const next = waiting.shift()
    if (next) next.start()
    else active--
  }

  const readCachedEntry = async (
    namespace: 'meta' | 'img',
    key: string,
  ): Promise<DecodedRelayEntry | null> => {
    if (store) {
      const raw = await store.getBytes(`relay:${namespace}:${key}`)
      return raw ? decodeRelayEntry(raw) : null
    }
    const existing = cache.get(key)
    if (existing && existing.expires > now()) {
      return {
        bytes: existing.bytes,
        contentType: existing.contentType,
        gzipped: existing.gzipped,
        status: existing.status,
      }
    }
    return null
  }

  const readCachedEntryWithSignal = async (
    namespace: 'meta' | 'img',
    key: string,
    signal: AbortSignal,
  ): Promise<DecodedRelayEntry | null> => {
    if (signal.aborted) throw new ProviderRelayError('Provider request timed out.', 504)
    if (!store) return readCachedEntry(namespace, key)
    return await new Promise<DecodedRelayEntry | null>((resolve, reject) => {
      const onAbort = () => reject(new ProviderRelayError('Provider request timed out.', 504))
      signal.addEventListener('abort', onAbort, { once: true })
      readCachedEntry(namespace, key).then(
        (entry) => {
          signal.removeEventListener('abort', onAbort)
          resolve(entry)
        },
        (error: unknown) => {
          signal.removeEventListener('abort', onAbort)
          reject(error instanceof Error ? error : new Error(String(error)))
        },
      )
    })
  }

  const writeCachedEntry = async (
    namespace: 'meta' | 'img',
    key: string,
    entry: DecodedRelayEntry,
    ttlMs: number,
  ): Promise<void> => {
    if (store) {
      const redisKey = `relay:${namespace}:${key}`
      const encoded = encodeRelayEntry(entry)
      await store.setBytes(redisKey, encoded, ttlMs)
      if (namespace === 'img' && entry.status !== 404) {
        trackRedisImage(redisKey, encoded.byteLength)
      }
      return
    }
    rememberLocal({
      bytes: entry.bytes,
      contentType: entry.contentType,
      expires: now() + ttlMs,
      gzipped: entry.gzipped,
      key,
      status: entry.status,
      version: ++version,
    })
  }

  const requestMetadata = (
    key: string,
    url: string,
    kind: 'catalog' | 'cosmetics' | 'presence',
    body?: string,
  ): Promise<DecodedRelayEntry> => {
    if (!store && kind !== 'presence') {
      const existing = cache.get(key)
      if (existing && existing.expires > now()) {
        return Promise.resolve({
          bytes: existing.bytes,
          contentType: existing.contentType,
          gzipped: existing.gzipped,
          status: existing.status,
        })
      }
    }
    const inflight = pending.get(key)
    if (inflight) return inflight
    if (pending.size + pendingImages >= maxPending)
      return Promise.reject(new ProviderRelayError('Provider relay is busy.', 503))
    const signal = AbortSignal.timeout(options.timeoutMs ?? 10_000)
    const task = (async (): Promise<DecodedRelayEntry> => {
      if (store && kind !== 'presence') {
        const cached = await readCachedEntryWithSignal('meta', key, signal)
        if (cached) return cached
      }
      await acquire(signal)
      try {
        const upstream = await fetcher(url, {
          method: body === undefined ? 'GET' : 'POST',
          redirect: 'error',
          headers:
            body === undefined
              ? { Accept: 'application/json' }
              : { Accept: 'application/json', 'Content-Type': 'application/json' },
          ...(body === undefined ? {} : { body }),
          signal,
        })
        if (!upstream.ok && upstream.status !== 404) {
          await upstream.body?.cancel()
          throw new ProviderRelayError('Provider returned HTTP ' + upstream.status + '.', 502)
        }
        const limit = options.metadataBytes ?? 8 * 1024 * 1024
        const contentType = upstream.headers.get('content-type') ?? ''
        let data: Uint8Array<ArrayBuffer>
        if (upstream.status === 404) {
          await upstream.body?.cancel()
          data = new Uint8Array(0)
        } else {
          data = await readRelayBody(upstream, limit)
        }
        if (upstream.ok && data.length && !looksLikeJsonDocument(data, contentType)) {
          throw new ProviderRelayError('Provider returned invalid JSON.', 502)
        }
        const shouldCache = kind !== 'presence'
        let storedBytes = data
        let gzipped = false
        if (shouldCache && upstream.ok && data.byteLength >= GZIP_THRESHOLD_BYTES) {
          const compressed = Bun.gzipSync(data)
          if (compressed.byteLength < data.byteLength) {
            storedBytes = compressed
            gzipped = true
          }
        }
        const entry: DecodedRelayEntry = {
          bytes: storedBytes,
          contentType: upstream.status === 404 ? 'text/plain; charset=utf-8' : contentType,
          gzipped,
          status: upstream.status,
        }
        if (shouldCache) {
          const ttlMs =
            upstream.status === 404
              ? NEGATIVE_TTL_MS
              : kind === 'catalog'
                ? CATALOG_TTL_MS
                : COSMETICS_TTL_MS
          await writeCachedEntry('meta', key, entry, ttlMs)
        }
        return entry
      } catch (error) {
        if (signal.aborted) throw new ProviderRelayError('Provider request timed out.', 504)
        throw error
      } finally {
        release()
      }
    })().finally(() => pending.delete(key))
    pending.set(key, task)
    return task
  }

  const metadataResponse = (
    entry: DecodedRelayEntry,
    requestOptions?: MetadataRequestOptions,
  ): Response => {
    const acceptGzip = requestOptions?.acceptGzip === true
    const headers: Record<string, string> = {
      'Content-Type': entry.contentType || 'application/json',
      'Cache-Control': entry.status === 404 ? 'public, max-age=30' : 'private, max-age=60',
      'Access-Control-Allow-Origin': '*',
      'X-Content-Type-Options': 'nosniff',
      'X-Proxy-By': 'twirchat',
    }
    if (entry.gzipped) {
      headers.Vary = 'Accept-Encoding'
      if (acceptGzip) headers['Content-Encoding'] = 'gzip'
    }
    const payload =
      entry.status === 204
        ? null
        : entry.gzipped && !acceptGzip
          ? Bun.gunzipSync(entry.bytes)
          : entry.bytes
    return new Response(payload, { status: entry.status, headers })
  }

  const notFoundResponse = (): Response =>
    new Response(null, {
      status: 404,
      headers: {
        'Content-Type': 'text/plain; charset=utf-8',
        'Cache-Control': 'public, max-age=30',
        'Access-Control-Allow-Origin': '*',
        'X-Content-Type-Options': 'nosniff',
        'X-Proxy-By': 'twirchat',
      },
    })

  return {
    async image(source: string): Promise<Response> {
      const target = providerImageSource(source)
      if (!target) throw new ProviderRelayError('Unsupported provider image URL.')
      const key = target.href
      if (!store) {
        const existing = cache.get(key)
        if (existing && existing.expires > now()) {
          return notFoundResponse()
        }
      }
      if (pending.size + pendingImages >= maxPending)
        throw new ProviderRelayError('Provider relay is busy.', 503)
      pendingImages++
      let acquired = false
      let slotReleased = false
      const releaseImageSlot = () => {
        if (slotReleased) return
        slotReleased = true
        pendingImages--
        if (acquired) release()
      }
      const signal = AbortSignal.timeout(options.timeoutMs ?? 10_000)
      try {
        if (store) {
          const existing = await readCachedEntryWithSignal('img', key, signal)
          if (existing) {
            releaseImageSlot()
            if (existing.status === 404) return notFoundResponse()
            return new Response(existing.bytes, {
              status: existing.status,
              headers: {
                'Content-Type': existing.contentType,
                'Content-Length': String(existing.bytes.byteLength),
                'Cache-Control': 'public, max-age=86400',
                'Access-Control-Allow-Origin': '*',
                'X-Content-Type-Options': 'nosniff',
                'X-Proxy-By': 'twirchat',
              },
            })
          }
        }
        await acquire(signal)
        acquired = true
        const upstream = await fetcher(key, {
          method: 'GET',
          redirect: 'error',
          headers: { Accept: 'image/avif,image/webp,image/*' },
          signal,
        })
        if (upstream.status === 404) {
          await upstream.body?.cancel()
          await writeCachedEntry(
            'img',
            key,
            {
              bytes: new Uint8Array(0),
              contentType: 'text/plain; charset=utf-8',
              gzipped: false,
              status: 404,
            },
            NEGATIVE_TTL_MS,
          )
          releaseImageSlot()
          return notFoundResponse()
        }
        if (!upstream.ok) {
          await upstream.body?.cancel()
          throw new ProviderRelayError('Provider returned HTTP ' + upstream.status + '.', 502)
        }
        const limit = options.imageBytes ?? 20 * 1024 * 1024
        const contentLength = Number(upstream.headers.get('content-length'))
        if (contentLength > limit) {
          await upstream.body?.cancel()
          throw new ProviderRelayError('Provider response is too large.', 413)
        }
        const contentType = upstream.headers.get('content-type') ?? ''
        if (!/^image\//i.test(contentType)) {
          await upstream.body?.cancel()
          throw new ProviderRelayError('Provider returned an unsupported image.', 502)
        }
        const headers: Record<string, string> = {
          'Content-Type': contentType,
          'Cache-Control': 'public, max-age=86400',
          'Access-Control-Allow-Origin': '*',
          'X-Content-Type-Options': 'nosniff',
          'X-Proxy-By': 'twirchat',
        }
        const rawLength = upstream.headers.get('content-length')
        if (rawLength && /^\d+$/.test(rawLength)) headers['Content-Length'] = rawLength
        if (!upstream.body) {
          releaseImageSlot()
          return new Response(null, { status: upstream.status, headers })
        }
        const shouldCacheImage =
          store !== undefined &&
          (Number.isNaN(contentLength) || contentLength <= maxCachedImageBytes)
        const capture: ImageCacheCapture | undefined = shouldCacheImage
          ? {
              maxBytes: maxCachedImageBytes,
              onComplete(imageBytes) {
                writeCachedEntry(
                  'img',
                  key,
                  {
                    bytes: imageBytes,
                    contentType,
                    gzipped: false,
                    status: upstream.status,
                  },
                  IMAGE_TTL_MS,
                ).catch(() => {})
              },
            }
          : undefined
        return new Response(
          createLimitedImageStream(upstream.body, limit, releaseImageSlot, capture),
          { status: upstream.status, headers },
        )
      } catch (error) {
        releaseImageSlot()
        if (signal.aborted) throw new ProviderRelayError('Provider request timed out.', 504)
        throw error
      }
    },
    async metadata(
      source: string,
      body?: unknown,
      requestOptions?: MetadataRequestOptions,
    ): Promise<Response> {
      const target = providerMetadataTarget(source)
      if (!target) throw new ProviderRelayError('Unsupported provider metadata URL.')
      if (target.kind === 'catalog') {
        if (body !== undefined) throw new ProviderRelayError('Catalog requests must use GET.')
        return metadataResponse(
          await requestMetadata(target.url.href, target.url.href, 'catalog'),
          requestOptions,
        )
      }
      const parsed =
        target.kind === 'cosmetics'
          ? cosmeticsSchema.safeParse(body)
          : presenceSchema.safeParse(body)
      if (!parsed.success) throw new ProviderRelayError('Invalid provider request.')
      const serialized = JSON.stringify(parsed.data)
      return metadataResponse(
        await requestMetadata(
          target.url.href + ':' + serialized,
          target.url.href,
          target.kind,
          serialized,
        ),
        requestOptions,
      )
    },
  }
}

export const providerRelay = createProviderRelay({ store: sharedCacheStore })
