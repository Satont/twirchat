import { describe, expect, spyOn, test } from 'bun:test'

import type { BackendToDesktopMessage, SevenTVEmote } from '@twirchat/shared'

import type { CacheStore } from '../src/cache/store'
import { SevenTVCache } from '../src/seventv/cache'
import { sevenTVChannelKey } from '../src/seventv/channel-key'
import { SevenTVEventClient } from '../src/seventv/event-client'
import type { SevenTVEvent } from '../src/seventv/event-schemas'
import { SevenTVSubscriptionManager } from '../src/seventv/subscription-manager'

interface FakeHashStore extends CacheStore {
  hashMap: Map<string, { fields: Map<string, string>; expiresAt: number }>
  failHvals: boolean
}

function createFakeHashStore(now: () => number = Date.now): FakeHashStore {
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
  const store: FakeHashStore = {
    close() {},
    async delete(...keys) {
      for (const key of keys) hashMap.delete(key)
    },
    failHvals: false,
    async getBytes() {
      return null
    },
    async getJson() {
      return null
    },
    hashMap,
    async hdel(key, ...fields) {
      const entry = liveHash(key)
      if (!entry) return
      for (const field of fields) entry.fields.delete(field)
      if (entry.fields.size === 0) hashMap.delete(key)
    },
    async hget(key, field) {
      return liveHash(key)?.fields.get(field) ?? null
    },
    async hgetall(key) {
      const entry = liveHash(key)
      if (!entry || entry.fields.size === 0) return null
      return Object.fromEntries(entry.fields)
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
    async hvals(key) {
      if (store.failHvals) return null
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
    async setBytes() {},
    async setJson() {},
  }
  return store
}

function makeEmote(id: string, alias: string, name = alias): SevenTVEmote {
  return {
    alias,
    animated: false,
    aspectRatio: 1.5,
    id,
    imageUrl: `https://cdn.7tv.app/emote/${id}/4x.webp`,
    name,
    zeroWidth: false,
  }
}

function makeCatalogItem(id: string, alias: string, defaultName = alias) {
  return {
    alias,
    emote: {
      aspectRatio: 2,
      defaultName,
      flags: { animated: true },
      id,
      images: [
        {
          frameCount: 1,
          height: 128,
          mime: 'image/webp',
          scale: 4,
          size: 4096,
          url: `https://cdn.7tv.app/emote/${id}/4x.webp`,
          width: 256,
        },
      ],
    },
    flags: { zeroWidth: true },
    id,
  }
}

function makeEventClient() {
  const client = new SevenTVEventClient()
  client.connect = async () => {}
  client.subscribe = () => {}
  client.unsubscribe = () => {}
  return {
    client,
    emit(event: SevenTVEvent) {
      client.onEvent?.(event)
    },
  }
}

describe('SevenTVCache with Redis hash store', () => {
  test('stores metadata and emotes in separate hashes, mutates O(1) fields, and tolerates corrupt rows', async () => {
    let time = 10_000
    const clock = spyOn(Date, 'now').mockImplementation(() => time)
    const store = createFakeHashStore(() => time)
    const cache = new SevenTVCache(store)
    const key = sevenTVChannelKey('kick', 'satont')

    try {
      expect(cache.usesExternalStore).toBe(true)

      const emoteUpper = makeEmote('e-upper', 'WW', 'WideW')
      const emoteLower = makeEmote('e-lower', 'ww', 'SmallW')
      await cache.saveSnapshot(
        key,
        {
          emotes: new Map([
            [emoteUpper.alias, emoteUpper],
            [emoteLower.alias, emoteLower],
          ]),
          id: 'set-1',
          name: 'Main Set',
          platformUserId: '777',
          userId: 'user-1',
        },
        1000,
      )

      // In-process map stays completely empty in external-store mode
      expect(cache.get(key)).toBeUndefined()
      expect(store.hashMap.has(`seventv:meta:${key}`)).toBe(true)
      expect(store.hashMap.has(`seventv:emotes:${key}`)).toBe(true)

      const meta = await cache.loadMeta(key)
      expect(meta).toEqual({
        expired: false,
        meta: { id: 'set-1', name: 'Main Set', platformUserId: '777', userId: 'user-1' },
      })

      // Case-distinct aliases coexist by emote.id
      const emotes = await cache.loadEmotes(key)
      expect(emotes?.map((emote) => `${emote.id}:${emote.alias}`).toSorted()).toEqual([
        'e-lower:ww',
        'e-upper:WW',
      ])

      // O(1) upsert, rename, set rename, remove
      const added = makeEmote('e-new', 'KEKW')
      await cache.upsertEmote(key, added)
      const renamed = await cache.renameEmote(key, 'e-upper', 'WIDER')
      expect(renamed?.name).toBe('WideW')
      expect(renamed?.alias).toBe('WIDER')
      await cache.renameSet(key, 'Renamed Set')
      await cache.removeEmote(key, 'e-lower')

      expect((await cache.loadMeta(key))?.meta).toMatchObject({ id: 'set-1', name: 'Renamed Set' })
      expect(
        (await cache.loadEmotes(key))?.map((emote) => `${emote.id}:${emote.alias}`).toSorted(),
      ).toEqual(['e-new:KEKW', 'e-upper:WIDER'])

      // Corrupt hash field is ignored without breaking valid emotes
      store.hashMap.get(`seventv:emotes:${key}`)?.fields.set('broken', '{not-json')
      store.hashMap
        .get(`seventv:emotes:${key}`)
        ?.fields.set('bad-shape', JSON.stringify({ id: 123 }))
      expect((await cache.loadEmotes(key))?.map((emote) => emote.id).toSorted()).toEqual([
        'e-new',
        'e-upper',
      ])

      // Logical expiry flips after TTL while stale hash stays readable in Redis
      time += 1001
      const stale = await cache.loadMeta(key)
      expect(stale?.expired).toBe(true)
      expect(stale?.meta.name).toBe('Renamed Set')
      expect(await cache.loadEmotes(key)).toHaveLength(2)

      // After full hard TTL expiry, renameSet does not resurrect a partial meta hash
      time += 2 * 60 * 60 * 1000
      await cache.renameSet(key, 'Ghost Name')
      expect(store.hashMap.has(`seventv:meta:${key}`)).toBe(false)
    } finally {
      clock.mockRestore()
    }
  })

  test('SevenTVSubscriptionManager shares emote sets via Redis across instances and applies live EventAPI deltas', async () => {
    const originalFetch = globalThis.fetch
    let fetchCount = 0
    const activeSetId = 'set-1'
    const activeSetName = 'First Set'
    let failGraphQL = false

    globalThis.fetch = Object.assign(
      async (_input: string | URL | Request, init?: RequestInit) => {
        fetchCount++
        if (failGraphQL) throw new Error('7TV GraphQL down')
        const body = typeof init?.body === 'string' ? JSON.parse(init.body) : {}
        if (body?.variables?.id === 'set-2') {
          return Response.json({
            data: {
              emoteSets: {
                emoteSet: {
                  emotes: { items: [makeCatalogItem('e-sw', 'Switched')] },
                  id: 'set-2',
                  name: 'Second Set',
                },
              },
            },
          })
        }
        return Response.json({
          data: {
            users: {
              userByConnection: {
                id: 'user-42',
                style: {
                  activeEmoteSet: {
                    emotes: {
                      items: [
                        makeCatalogItem('e-1', 'CatJam', 'catJAM'),
                        makeCatalogItem('e-2', 'WW', 'WideW'),
                      ],
                    },
                    id: activeSetId,
                    name: activeSetName,
                  },
                },
              },
            },
          },
        })
      },
      { preconnect: originalFetch.preconnect },
    )

    let time = 50_000
    const clock = spyOn(Date, 'now').mockImplementation(() => time)
    const store = createFakeHashStore(() => time)
    const key = sevenTVChannelKey('kick', 'channel-1')

    try {
      const sentA: Array<{ client: string; message: BackendToDesktopMessage }> = []
      const eventsA = makeEventClient()
      const cacheA = new SevenTVCache(store)
      const managerA = new SevenTVSubscriptionManager(eventsA.client, cacheA, (client, message) => {
        sentA.push({ client, message })
      })

      // 1. Cold subscribe fetches from 7TV once and writes Redis Hashes (nothing in local Map)
      await managerA.subscribeClient(
        'client-1',
        [{ channelId: 'channel-1', platform: 'kick' }],
        () => true,
      )
      expect(fetchCount).toBe(1)
      expect(cacheA.get(key)).toBeUndefined()
      expect(sentA.at(-1)?.message).toMatchObject({
        channelId: 'channel-1',
        type: 'seventv_emote_set',
      })

      // 2. Live EventAPI pushed + updated (alias & set name) + pulled apply O(1) Redis Hash mutations
      eventsA.emit({
        body: {
          actor: { display_name: 'Mod', username: 'mod' },
          id: 'set-1',
          pushed: [
            {
              index: 0,
              key: 'emotes',
              type: 'object',
              value: {
                data: {
                  animated: false,
                  host: { files: [{ name: '4x.webp' }], url: '//cdn.7tv.app/emote/e-3' },
                },
                id: 'e-3',
                name: 'Pepega',
              },
            },
          ],
          updated: [
            {
              key: 'name',
              kind: 'field',
              old_value: 'First Set',
              value: 'Updated Set',
            },
            {
              key: 'emotes',
              kind: 'emote',
              old_value: {
                data: {
                  animated: true,
                  host: { files: [{ name: '4x.webp' }], url: '//cdn.7tv.app/emote/e-1' },
                },
                id: 'e-1',
                name: 'CatJam',
              },
              value: {
                data: {
                  animated: true,
                  host: { files: [{ name: '4x.webp' }], url: '//cdn.7tv.app/emote/e-1' },
                },
                id: 'e-1',
                name: 'JamCat',
              },
            },
          ],
          pulled: [
            {
              index: 0,
              key: 'emotes',
              old_value: {
                data: {
                  animated: true,
                  host: { files: [{ name: '4x.webp' }], url: '//cdn.7tv.app/emote/e-2' },
                },
                id: 'e-2',
                name: 'WW',
              },
              type: 'object',
            },
          ],
        },
        type: 'emote_set.update',
      })

      // 3. Second client joining immediately awaits queued mutations and reads exact updated set from Redis
      await managerA.subscribeClient(
        'client-2',
        [{ channelId: 'channel-1', platform: 'kick' }],
        () => true,
      )
      expect(fetchCount).toBe(1)
      const client2Snapshot = sentA.find(
        (entry) => entry.client === 'client-2' && entry.message.type === 'seventv_emote_set',
      )
      expect(client2Snapshot?.message.type).toBe('seventv_emote_set')
      if (client2Snapshot?.message.type === 'seventv_emote_set') {
        const byId = new Map(client2Snapshot.message.emotes.map((emote) => [emote.id, emote]))
        expect(Array.from(byId.keys()).toSorted()).toEqual(['e-1', 'e-3'])
        // Preserved canonical catalog metadata (aspectRatio: 2, zeroWidth: true, name: 'catJAM') on rename
        expect(byId.get('e-1')).toMatchObject({
          alias: 'JamCat',
          aspectRatio: 2,
          name: 'catJAM',
          zeroWidth: true,
        })
        expect(byId.get('e-3')?.alias).toBe('Pepega')
      }

      // 4. Separate manager instance (simulating pod restart) loads directly from Redis with 0 fetches
      const sentB: Array<{ client: string; message: BackendToDesktopMessage }> = []
      const eventsB = makeEventClient()
      const cacheB = new SevenTVCache(store)
      const managerB = new SevenTVSubscriptionManager(eventsB.client, cacheB, (client, message) => {
        sentB.push({ client, message })
      })
      await managerB.subscribeClient(
        'client-3',
        [{ channelId: 'channel-1', platform: 'kick' }],
        () => true,
      )
      expect(fetchCount).toBe(1)
      expect(sentB.at(-1)?.message.type).toBe('seventv_emote_set')
      if (sentB.at(-1)?.message.type === 'seventv_emote_set') {
        expect(sentB.at(-1)?.message).toMatchObject({ channelId: 'channel-1' })
      }
      expect((await cacheB.loadMeta(key))?.meta.name).toBe('Updated Set')

      // 5. Active emote set switch atomically replaces Redis Hash (no stale emotes left behind)
      eventsA.emit({
        body: { activeSetId: 'set-2', id: 'user-42' },
        type: 'user.update',
      })
      // Wait for switch fetch + Redis replaceHash
      await Bun.sleep(10)
      await managerA.flushPendingWrites()
      expect((await cacheA.loadEmotes(key))?.map((emote) => emote.id)).toEqual(['e-sw'])
      expect((await cacheA.loadMeta(key))?.meta).toMatchObject({ id: 'set-2', name: 'Second Set' })

      // 6. Redis hvals failure during attachClient fails open by fetching directly from 7TV
      store.failHvals = true
      const beforeFallback = fetchCount
      await managerA.subscribeClient(
        'client-4',
        [{ channelId: 'channel-1', platform: 'kick' }],
        () => true,
      )
      expect(fetchCount).toBe(beforeFallback + 1)
      expect(
        sentA.some(
          (entry) => entry.client === 'client-4' && entry.message.type === 'seventv_emote_set',
        ),
      ).toBe(true)
      store.failHvals = false

      // 7. Stale Redis fallback when logical TTL expires and 7TV GraphQL is down
      managerA.cleanupClient('client-1')
      managerA.cleanupClient('client-2')
      managerA.cleanupClient('client-4')
      managerB.cleanupClient('client-3')
      time += 10 * 60 * 1000
      failGraphQL = true
      const sentStale: BackendToDesktopMessage[] = []
      const managerC = new SevenTVSubscriptionManager(
        makeEventClient().client,
        new SevenTVCache(store),
        (_client, message) => sentStale.push(message),
      )
      await managerC.subscribeClient(
        'client-stale',
        [{ channelId: 'channel-1', platform: 'kick' }],
        () => true,
      )
      expect(sentStale).toHaveLength(1)
      expect(sentStale[0]?.type).toBe('seventv_emote_set')
    } finally {
      globalThis.fetch = originalFetch
      clock.mockRestore()
    }
  })
})
