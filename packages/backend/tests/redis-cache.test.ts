import { afterAll, describe, expect, test } from 'bun:test'

import { createEmoteCatalogService } from '../src/api/emote-catalog'
import { createProviderRelay } from '../src/api/provider-relay'
import { createStaleCache } from '../src/api/stale-cache'
import { isValidRedisUrl, type CacheStore } from '../src/cache/store'

function createFakeStore(now: () => number = Date.now): CacheStore & {
  bytesMap: Map<string, { value: Uint8Array<ArrayBuffer>; expiresAt: number }>
  jsonMap: Map<string, { value: string; expiresAt: number }>
  hashMap: Map<string, { fields: Map<string, string>; expiresAt: number }>
} {
  const bytesMap = new Map<string, { value: Uint8Array<ArrayBuffer>; expiresAt: number }>()
  const jsonMap = new Map<string, { value: string; expiresAt: number }>()
  const hashMap = new Map<string, { fields: Map<string, string>; expiresAt: number }>()
  const liveHash = (key: string) => {
    const entry = hashMap.get(key)
    if (!entry) return undefined
    if (entry.expiresAt <= now()) {
      hashMap.delete(key)
      return undefined
    }
    return entry
  }
  return {
    bytesMap,
    hashMap,
    jsonMap,
    async getBytes(key) {
      const entry = bytesMap.get(key)
      if (!entry) return null
      if (entry.expiresAt <= now()) {
        bytesMap.delete(key)
        return null
      }
      return entry.value
    },
    async setBytes(key, value, ttlMs) {
      bytesMap.set(key, { expiresAt: now() + ttlMs, value: value.slice() })
    },
    async getJson(key, parse) {
      const entry = jsonMap.get(key)
      if (!entry) return null
      if (entry.expiresAt <= now()) {
        jsonMap.delete(key)
        return null
      }
      try {
        const parsed = parse(JSON.parse(entry.value))
        return parsed === undefined ? null : parsed
      } catch {
        return null
      }
    },
    async setJson(key, value, ttlMs) {
      jsonMap.set(key, { expiresAt: now() + ttlMs, value: JSON.stringify(value) })
    },
    async hget(key, field) {
      return liveHash(key)?.fields.get(field) ?? null
    },
    async hset(key, fields, ttlMs) {
      const entries = Object.entries(fields)
      if (entries.length === 0) return
      const existing = liveHash(key) ?? {
        expiresAt: Number.POSITIVE_INFINITY,
        fields: new Map<string, string>(),
      }
      for (const [field, value] of entries) existing.fields.set(field, value)
      if (ttlMs !== undefined) existing.expiresAt = now() + ttlMs
      hashMap.set(key, existing)
    },
    async hdel(key, ...fields) {
      const entry = liveHash(key)
      if (!entry) return
      for (const field of fields) entry.fields.delete(field)
      if (entry.fields.size === 0) hashMap.delete(key)
    },
    async hgetall(key) {
      const entry = liveHash(key)
      if (!entry || entry.fields.size === 0) return null
      return Object.fromEntries(entry.fields)
    },
    async hvals(key) {
      const entry = liveHash(key)
      return entry ? Array.from(entry.fields.values()) : []
    },
    async replaceHash(key, fields, ttlMs) {
      const entries = Object.entries(fields)
      if (entries.length === 0) {
        hashMap.delete(key)
        return
      }
      hashMap.set(key, {
        expiresAt: now() + ttlMs,
        fields: new Map(entries),
      })
    },
    async delete(...keys) {
      for (const key of keys) {
        bytesMap.delete(key)
        jsonMap.delete(key)
        hashMap.delete(key)
      }
    },
    close() {},
  }
}

const upstreamCalls: string[] = []
const upstream = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  fetch(request) {
    const path = new URL(request.url).pathname
    upstreamCalls.push(path)
    if (path.endsWith('/small.gif'))
      return new Response(new Uint8Array([71, 73, 70, 56, 57, 97]), {
        headers: { 'Content-Type': 'image/gif' },
      })
    if (path.endsWith('/oversize.webp'))
      return new Response(new Uint8Array(64), {
        headers: { 'Content-Type': 'image/webp' },
      })
    if (path.endsWith('/missing')) return new Response('nope', { status: 404 })
    if (path.endsWith('/catalog_big'))
      return Response.json({
        items: Array.from({ length: 120 }, (_, index) => ({
          id: `item-${index}`,
          name: `Emote${index}`,
        })),
      })
    return Response.json({ ok: true })
  },
})

const fetchUpstream = (source: string, init?: RequestInit) =>
  fetch(upstream.url.origin + new URL(source).pathname, init)

afterAll(async () => {
  await upstream.stop(true)
})

describe('Redis cache store integration', () => {
  test('validates Redis and Valkey URLs', () => {
    expect(isValidRedisUrl('redis://localhost:6379')).toBe(true)
    expect(isValidRedisUrl('rediss://:pass@redis.internal:6379/1')).toBe(true)
    expect(isValidRedisUrl('valkey://127.0.0.1:6379')).toBe(true)
    expect(isValidRedisUrl('valkeys://cache.example.com:6379')).toBe(true)
    expect(isValidRedisUrl('http://localhost:6379')).toBe(false)
    expect(isValidRedisUrl('redis://')).toBe(false)
    expect(isValidRedisUrl('')).toBe(false)
  })

  test('provider relay caches images <= maxCachedImageBytes and gzipped metadata in store, skipping oversized images', async () => {
    const store = createFakeStore()
    const relayA = createProviderRelay({
      fetch: fetchUpstream,
      maxCachedImageBytes: 32,
      store,
    })
    const relayB = createProviderRelay({
      fetch: fetchUpstream,
      maxCachedImageBytes: 32,
      store,
    })

    const beforeImg = upstreamCalls.length
    const firstImg = await relayA.image('https://cdn.7tv.app/emote/abc/small.gif')
    expect(await firstImg.text()).toBe('GIF89a')
    expect(upstreamCalls.length - beforeImg).toBe(1)

    // Allow async post-EOF store write to flush
    await Bun.sleep(5)

    // A separate relay instance (simulating pod restart) serves the image from store
    const cachedImg = await relayB.image('https://cdn.7tv.app/emote/abc/small.gif')
    expect(cachedImg.headers.get('content-type')).toBe('image/gif')
    expect(cachedImg.headers.get('cache-control')).toBe('public, max-age=86400')
    expect(await cachedImg.text()).toBe('GIF89a')
    expect(upstreamCalls.length - beforeImg).toBe(1)

    // Oversized image (> maxCachedImageBytes) streams through without caching
    const beforeBig = upstreamCalls.length
    const big1 = await relayA.image('https://cdn.7tv.app/emote/abc/oversize.webp')
    expect((await big1.arrayBuffer()).byteLength).toBe(64)
    const big2 = await relayB.image('https://cdn.7tv.app/emote/abc/oversize.webp')
    expect((await big2.arrayBuffer()).byteLength).toBe(64)
    expect(upstreamCalls.length - beforeBig).toBe(2)

    // Gzipped metadata catalog shared through store across instances
    const beforeMeta = upstreamCalls.length
    const meta1 = await relayA.metadata('https://api.frankerfacez.com/v1/room/catalog_big')
    const meta1Json = await meta1.json()
    const meta2 = await relayB.metadata(
      'https://api.frankerfacez.com/v1/room/catalog_big',
      undefined,
      { acceptGzip: true },
    )
    expect(upstreamCalls.length - beforeMeta).toBe(1)
    expect(meta2.headers.get('content-encoding')).toBe('gzip')
    const gunzipped = JSON.parse(
      new TextDecoder().decode(Bun.gunzipSync(new Uint8Array(await meta2.arrayBuffer()))),
    )
    expect(gunzipped).toEqual(meta1Json)

    // Corrupt store entry is ignored and reloaded cleanly from upstream
    store.bytesMap.set('relay:meta:https://api.frankerfacez.com/v1/room/catalog_big', {
      expiresAt: Date.now() + 60_000,
      value: new Uint8Array([0, 0, 0, 5, 1, 2, 3]),
    })
    const recovered = await relayB.metadata('https://api.frankerfacez.com/v1/room/catalog_big')
    expect(recovered.status).toBe(200)
    expect(upstreamCalls.length - beforeMeta).toBe(2)
  })

  test('stale cache shares entries across instances and serves stale values from store on reload failure', async () => {
    let time = 1000
    const store = createFakeStore(() => time)
    let version = 0
    let shouldFail = false
    const makeCache = () =>
      createStaleCache({
        load: async () => {
          if (shouldFail) throw new Error('upstream down')
          return `v${++version}`
        },
        maxEntries: 8,
        name: 'badges-test',
        now: () => time,
        parse: (value) => (typeof value === 'string' ? value : undefined),
        retryMs: 100,
        store,
        ttlMs: 1000,
      })

    const cacheA = makeCache()
    const cacheB = makeCache()
    expect(await cacheA.get('global')).toBe('v1')
    expect(await cacheB.get('global')).toBe('v1')
    expect(version).toBe(1)

    // Expire freshness, fail reload -> serves stale v1 from store and delays retry by retryMs
    time += 1000
    shouldFail = true
    expect(await cacheB.get('global')).toBe('v1')
    time += 99
    expect(await cacheB.get('global')).toBe('v1')

    // Recover after retryMs
    time += 1
    shouldFail = false
    expect(await cacheB.get('global')).toBe('v2')
  })

  test('emote catalog service shares channel identities and emote catalogs through store', async () => {
    const store = createFakeStore()
    const calls: string[] = []
    const mockFetch = async (url: string) => {
      calls.push(url)
      if (url.includes('/users?')) return Response.json({ data: [{ id: '42', login: 'satont' }] })
      return Response.json({
        data: [
          {
            format: ['static'],
            id: 'e1',
            name: 'Kappa',
            scale: ['1.0', '2.0', '3.0'],
            theme_mode: ['dark'],
          },
        ],
        template:
          'https://static-cdn.jtvnw.net/emoticons/v2/{{id}}/{{format}}/{{theme_mode}}/{{scale}}',
      })
    }

    const serviceA = createEmoteCatalogService(mockFetch, store)
    const serviceB = createEmoteCatalogService(mockFetch, store)

    expect(await serviceA.resolveTwitchChannel('satont')).toEqual({
      login: 'satont',
      platformUserId: '42',
    })
    // Second instance hits store by both login and numeric ID
    expect(await serviceB.resolveTwitchChannel('satont')).toEqual({
      login: 'satont',
      platformUserId: '42',
    })
    expect(await serviceB.resolveTwitchChannel('42')).toEqual({
      login: 'satont',
      platformUserId: '42',
    })
    expect(calls).toEqual(['https://api.twitch.tv/helix/users?login=satont'])

    const emotesA = await serviceA.getTwitchEmotes({ channelSlug: 'satont' })
    const emotesB = await serviceB.getTwitchEmotes({ channelSlug: 'satont' })
    expect(emotesB).toEqual(emotesA)
    expect(calls).toHaveLength(4)

    // Force refresh bypasses cached catalog
    await serviceB.getTwitchEmotes({ channelSlug: 'satont', force: true })
    expect(calls).toHaveLength(7)
  })

  test('provider relay bounds slow Redis lookups by maxPending/timeout and evicts oldest Redis images at aggregate cap', async () => {
    const slowGate = Promise.withResolvers<Uint8Array<ArrayBuffer> | null>()
    let getBytesCalls = 0
    const slowStore: CacheStore = {
      close() {},
      async delete() {},
      async getBytes() {
        getBytesCalls++
        return await slowGate.promise
      },
      async getJson() {
        return null
      },
      async hdel() {},
      async hget() {
        return null
      },
      async hgetall() {
        return null
      },
      async hset() {},
      async hvals() {
        return null
      },
      async replaceHash() {},
      async setBytes() {},
      async setJson() {},
    }
    const bounded = createProviderRelay({
      fetch: fetchUpstream,
      maxPending: 1,
      store: slowStore,
      timeoutMs: 30,
    })
    const firstImg = bounded.image('https://cdn.7tv.app/emote/bound/small.gif')
    await expect(bounded.image('https://cdn.7tv.app/emote/bound2/small.gif')).rejects.toThrow(
      'busy',
    )
    await expect(firstImg).rejects.toThrow('timed out')
    expect(getBytesCalls).toBe(1)
    slowGate.resolve(null)

    const cappedStore = createFakeStore()
    const cappedRelay = createProviderRelay({
      fetch: fetchUpstream,
      maxCachedImageBytes: 64,
      maxRedisImageEntries: 1,
      store: cappedStore,
    })
    const first = await cappedRelay.image('https://cdn.7tv.app/emote/cap1/small.gif')
    await first.arrayBuffer()
    await Bun.sleep(5)
    expect(cappedStore.bytesMap.has('relay:img:https://cdn.7tv.app/emote/cap1/small.gif')).toBe(
      true,
    )

    const second = await cappedRelay.image('https://cdn.7tv.app/emote/cap2/small.gif')
    await second.arrayBuffer()
    await Bun.sleep(5)
    expect(cappedStore.bytesMap.has('relay:img:https://cdn.7tv.app/emote/cap1/small.gif')).toBe(
      false,
    )
    expect(cappedStore.bytesMap.has('relay:img:https://cdn.7tv.app/emote/cap2/small.gif')).toBe(
      true,
    )
  })
})
