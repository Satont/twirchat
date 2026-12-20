import { afterAll, expect, test } from 'bun:test'

import {
  SEVENTV_COSMETICS_INVENTORY_QUERY,
  SEVENTV_COSMETICS_QUERY,
} from '@twirchat/shared/emote-proxy'

import { createProviderRelay } from '../src/api/provider-relay'
import { createProviderProxyRoutes } from '../src/routes/provider-proxy'
import { handleSevenTVImageProxy } from '../src/seventv/image-proxy'

const calls: Array<{ path: string; headers: Headers; method: string; body: string }> = []
const upstream = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  async fetch(request) {
    const path = new URL(request.url).pathname
    calls.push({
      path,
      headers: request.headers,
      method: request.method,
      body: await request.text(),
    })
    if (path.endsWith('/slow')) {
      await Bun.sleep(80)
      return new Response('slow', { headers: { 'Content-Type': 'image/png' } })
    }
    if (path.endsWith('/large'))
      return new Response(new Uint8Array(50), { headers: { 'Content-Type': 'image/png' } })
    if (path.endsWith('/chunked')) {
      let sent = 0
      return new Response(
        new ReadableStream({
          async pull(controller) {
            await Bun.sleep(1)
            if (sent < 2) {
              sent++
              controller.enqueue(new Uint8Array(20))
            } else {
              controller.close()
            }
          },
        }),
        { headers: { 'Content-Type': 'image/png' } },
      )
    }
    if (path.endsWith('/redirect')) return Response.redirect('http://127.0.0.1:1/private', 302)
    if (path.endsWith('/badtype')) return new Response('<html/>')
    if (path.endsWith('/missing')) return new Response('missing', { status: 404 })
    if (path.endsWith('/presences')) return new Response(null, { status: 204 })
    if (path.endsWith('.gif'))
      return new Response(new Uint8Array([71, 73, 70, 56, 57, 97]), {
        headers: { 'Content-Type': 'image/gif' },
      })
    if (path.endsWith('/large_catalog'))
      return Response.json({
        items: Array.from({ length: 120 }, (_, index) => ({
          id: `badge-${index}`,
          title: 'TwirChat Badge',
          url: `https://cdn.example.com/badges/${index}.webp`,
        })),
      })
    if (path.endsWith('/html_catalog'))
      return new Response('<html><body>error</body></html>', {
        headers: { 'Content-Type': 'text/html' },
      })
    if (/\/(?:emote|animated|static|badge|emoticon)\//.test(path))
      return new Response('image-bytes', { headers: { 'Content-Type': 'image/webp' } })
    return Response.json({ endpoint: path, ok: true })
  },
})
const fetchUpstream = (source: string, init?: RequestInit) =>
  fetch(upstream.url.origin + new URL(source).pathname, init)

afterAll(async () => {
  await upstream.stop(true)
})

test('image relay streams exact GIF/FFZ paths, bytes and content type without caching image bodies', async () => {
  const relay = createProviderRelay({ fetch: fetchUpstream })
  const source = 'https://cdn.7tv.app/emote/01GBFAYKGR000FWWN7MDZZ8XQN/4x.gif'
  const before = calls.length
  const first = await relay.image(source)
  expect(first.headers.get('content-type')).toBe('image/gif')
  expect(first.headers.get('cache-control')).toBe('public, max-age=86400')
  expect(first.headers.get('access-control-allow-origin')).toBe('*')
  expect(await first.bytes()).toEqual(new Uint8Array([71, 73, 70, 56, 57, 97]))
  expect(calls.length - before).toBe(1)
  expect(await (await relay.image(source)).text()).toBe('GIF89a')
  expect(calls.length - before).toBe(2)
  const ffz = await relay.image('https://cdn.frankerfacez.com/animated/123/4')
  await ffz.arrayBuffer()
  expect(calls.at(-1)?.path).toBe('/animated/123/4')
  expect(calls.at(-1)?.headers.get('x-client-secret')).toBeNull()
  expect(calls.at(-1)?.headers.get('authorization')).toBeNull()
})

test('relay rejects arbitrary hosts, credentials, ports, schemes, unsupported API paths and redirect escapes', async () => {
  const relay = createProviderRelay({ fetch: fetchUpstream })
  const before = calls.length
  for (const url of [
    'http://127.0.0.1/private',
    'https://cdn.7tv.app.evil.invalid/emote/1/2x.webp',
    'https://user:password@cdn.7tv.app/emote/1/2x.webp',
    'https://cdn.7tv.app:8443/emote/1/2x.webp',
    'https://cdn.7tv.app/admin',
    'file:///etc/passwd',
  ])
    await expect(relay.image(url)).rejects.toThrow('Unsupported provider image URL.')
  await expect(relay.metadata('https://7tv.io/v3/auth')).rejects.toThrow(
    'Unsupported provider metadata URL.',
  )
  expect(calls.length).toBe(before)
  await expect(relay.image('https://cdn.7tv.app/emote/1/redirect')).rejects.toThrow()
  expect(calls.at(-1)?.path).toBe('/emote/1/redirect')
})

test('relay bounds streamed responses, rejects non-images and HTML metadata, and expires negative cache', async () => {
  let now = 0
  const relay = createProviderRelay({ fetch: fetchUpstream, imageBytes: 32, now: () => now })
  await expect(relay.image('https://cdn.7tv.app/emote/1/large')).rejects.toThrow('too large')
  const chunked = await relay.image('https://cdn.7tv.app/emote/1/chunked')
  await expect(chunked.bytes()).rejects.toThrow('too large')
  await expect(relay.image('https://cdn.7tv.app/emote/1/badtype')).rejects.toThrow(
    'unsupported image',
  )
  await expect(relay.metadata('https://api.frankerfacez.com/v1/room/html_catalog')).rejects.toThrow(
    'invalid JSON',
  )
  const missing = 'https://cdn.7tv.app/emote/1/missing'
  const before = calls.length
  expect((await relay.image(missing)).status).toBe(404)
  await relay.image(missing)
  expect(calls.length - before).toBe(1)
  now = 30_001
  await relay.image(missing)
  expect(calls.length - before).toBe(2)
})

test('metadata cache gzips large catalogs, serves gzip when accepted, coalesces in-flight, and enforces byte budget', async () => {
  const relay = createProviderRelay({ fetch: fetchUpstream })
  const bigUrl = 'https://api.frankerfacez.com/v1/room/large_catalog'
  const startCalls = calls.length
  const [plain, gzipped] = await Promise.all([
    relay.metadata(bigUrl),
    relay.metadata(bigUrl, undefined, { acceptGzip: true }),
  ])
  expect(calls.length - startCalls).toBe(1)
  expect(plain.headers.get('content-encoding')).toBeNull()
  expect(gzipped.headers.get('content-encoding')).toBe('gzip')
  expect(gzipped.headers.get('vary')).toBe('Accept-Encoding')
  const plainBytes = new Uint8Array(await plain.arrayBuffer())
  const gzippedBytes = new Uint8Array(await gzipped.arrayBuffer())
  expect(gzippedBytes.byteLength).toBeLessThan(plainBytes.byteLength / 2)
  expect(Bun.gunzipSync(gzippedBytes)).toEqual(plainBytes)

  const budgeted = createProviderRelay({ fetch: fetchUpstream, maxBytes: 60, maxEntries: 2 })
  const firstCatalog = 'https://api.frankerfacez.com/v1/room/alpha'
  const secondCatalog = 'https://api.frankerfacez.com/v1/room/beta'
  const before = calls.length
  await budgeted.metadata(firstCatalog)
  await budgeted.metadata(firstCatalog)
  expect(calls.length - before).toBe(1)
  await budgeted.metadata(secondCatalog)
  await budgeted.metadata(firstCatalog)
  expect(calls.length - before).toBe(3)
  const limited = createProviderRelay({ fetch: fetchUpstream, maxPending: 1, timeoutMs: 15 })
  const slow = limited.image('https://cdn.7tv.app/emote/1/slow')
  await expect(limited.image('https://cdn.7tv.app/emote/2/slow')).rejects.toThrow('busy')
  await expect(slow).rejects.toThrow('timed out')
})

test('catalog, fixed cosmetics and opted-in presence are relayed without upstream credentials', async () => {
  const relay = createProviderRelay({ fetch: fetchUpstream })
  for (const url of [
    'https://api.betterttv.net/3/cached/emotes/global',
    'https://api.betterttv.net/3/cached/users/twitch/123',
    'https://api.betterttv.net/3/cached/badges',
    'https://api.frankerfacez.com/v1/set/global',
    'https://api.frankerfacez.com/v1/room/id/123',
    'https://api.frankerfacez.com/v1/room/satont',
    'https://api.frankerfacez.com/v1/badges',
    'https://7tv.io/v3/emote-sets/global',
    'https://7tv.io/v3/users/twitch/123',
    'https://api.ffzap.com/v1/supporters',
    'https://flxrs.com/api/badges',
    'https://raw.githubusercontent.com/chatsen/resources/master/assets/data.json',
    'https://chatterinohomies.com/api/badges/list',
    'https://twir.app/api/v1/public/badges',
  ]) {
    const result = await relay.metadata(url)
    expect(result.status).toBe(200)
    expect(await result.json()).toMatchObject({ ok: true })
  }
  const cosmetics = await relay.metadata('https://7tv.io/v4/gql', {
    query: SEVENTV_COSMETICS_QUERY,
    variables: { platform: 'TWITCH', platformId: '123' },
  })
  expect(cosmetics.status).toBe(200)
  expect(calls.at(-1)?.method).toBe('POST')
  expect(JSON.parse(calls.at(-1)?.body ?? '{}')).toMatchObject({ variables: { platformId: '123' } })
  const inventory = await relay.metadata('https://7tv.io/v4/gql', {
    query: SEVENTV_COSMETICS_INVENTORY_QUERY,
    variables: { platform: 'TWITCH', platformId: '123' },
  })
  expect(inventory.status).toBe(200)
  await expect(
    relay.metadata('https://7tv.io/v4/gql', { query: 'arbitrary mutation' }),
  ).rejects.toThrow('Invalid provider request')
  const presence = await relay.metadata('https://7tv.io/v3/users/abc/presences', {
    kind: 1,
    data: { id: '123', platform: 'KICK' },
  })
  expect(presence.status).toBe(204)
  expect(await presence.text()).toBe('')
})

test('HTTP routes preserve auth boundary and do not forward client headers', async () => {
  const routes = createProviderProxyRoutes(
    createProviderRelay({ fetch: fetchUpstream }),
    async (request) =>
      request.headers.get('x-client-secret')
        ? { clientSecret: 'test' }
        : new Response('unauthorized', { status: 401 }),
  )
  const endpoint =
    'http://localhost/api/provider-metadata?url=' +
    encodeURIComponent('https://api.betterttv.net/3/cached/emotes/global')
  expect((await routes['/api/provider-metadata'].GET(new Request(endpoint))).status).toBe(401)
  expect(
    (
      await routes['/api/provider-metadata'].GET(
        new Request(endpoint, {
          headers: {
            'x-client-secret': 'secret',
            authorization: 'do-not-forward',
            cookie: 'do-not-forward',
          },
        }),
      )
    ).status,
  ).toBe(200)
  expect(calls.at(-1)?.headers.get('authorization')).toBeNull()
  expect(calls.at(-1)?.headers.get('cookie')).toBeNull()
  expect(calls.at(-1)?.headers.get('x-client-secret')).toBeNull()
  const largeEndpoint =
    'http://localhost/api/provider-metadata?url=' +
    encodeURIComponent('https://api.frankerfacez.com/v1/room/large_catalog')
  const refusedGzip = await routes['/api/provider-metadata'].GET(
    new Request(largeEndpoint, {
      headers: { 'accept-encoding': 'gzip;q=0', 'x-client-secret': 'secret' },
    }),
  )
  expect(refusedGzip.headers.get('content-encoding')).toBeNull()
  const acceptedGzip = await routes['/api/provider-metadata'].GET(
    new Request(largeEndpoint, {
      headers: { 'accept-encoding': 'br, gzip;q=0.8', 'x-client-secret': 'secret' },
    }),
  )
  expect(acceptedGzip.headers.get('content-encoding')).toBe('gzip')
  expect(
    (
      await routes['/proxy/provider-image'].GET(
        new Request('http://localhost/proxy/provider-image?url=http://127.0.0.1/private'),
      )
    ).status,
  ).toBe(400)
})

test('legacy 7TV image request validates size, format and IDs before touching network', async () => {
  for (const path of [
    '/proxy/7tv/abc?size=../../etc',
    '/proxy/7tv/abc?format=html',
    '/proxy/7tv/abc/extra',
    '/proxy/7tv/',
  ])
    expect((await handleSevenTVImageProxy(new Request('http://localhost' + path))).status).toBe(400)
})

test('relay bounds active upstream work and recovers slots after queued timeouts', async () => {
  let active = 0,
    peak = 0
  const relay = createProviderRelay({
    maxConcurrent: 2,
    timeoutMs: 1000,
    async fetch(source, init) {
      active++
      peak = Math.max(peak, active)
      try {
        return await fetchUpstream(source, init)
      } finally {
        active--
      }
    },
  })
  await Promise.all(
    Array.from({ length: 5 }, async (_, index) => {
      const response = await relay.image('https://cdn.7tv.app/emote/' + index + '/slow')
      await response.arrayBuffer()
    }),
  )
  expect(peak).toBe(2)
  const short = createProviderRelay({ fetch: fetchUpstream, maxConcurrent: 1, timeoutMs: 15 })
  const results = await Promise.allSettled([
    short.image('https://cdn.7tv.app/emote/1/slow'),
    short.image('https://cdn.7tv.app/emote/2/slow'),
  ])
  expect(results.every((result) => result.status === 'rejected')).toBe(true)
  const fast = await short.image('https://cdn.7tv.app/emote/3/fast')
  expect(fast.status).toBe(200)
  await fast.arrayBuffer()
})
