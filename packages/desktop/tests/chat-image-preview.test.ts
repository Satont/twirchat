/* eslint-disable no-await-in-loop -- Keep the policy matrix deterministic and isolated. */
import { expect, test } from 'bun:test'

import {
  createChatImageFetcher,
  isImagePageUrl,
  isTelegramHostUrl,
  isTelegramPostUrl,
  isTelegramPreviewUrl,
} from '../src/services/chat/image-preview'

const PNG = Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82)
const IMAGE_URL = 'https://images.example.com/image'
const PUBLIC_V4 = '93.184.216.34'
const PUBLIC_V6 = '2606:4700::1111'

function imageResponse(): Response {
  return new Response(PNG, { headers: { 'Content-Type': 'Image/PNG; a=b' } })
}

function fixture(
  options: {
    addresses?: (hostname: string, signal: AbortSignal) => Promise<string[]>
    respond?: (index: number, signal?: AbortSignal | null) => Promise<Response> | Response
  } = {},
) {
  const queries: string[] = []
  const requests: Array<{ url: string; options: RequestInit }> = []
  const fetchImage = createChatImageFetcher({
    resolveAddresses: async (hostname, signal) => {
      queries.push(hostname)
      return options.addresses?.(hostname, signal) ?? [PUBLIC_V4]
    },
    fetch: async (url, init) => {
      requests.push({ url: url.href, options: init })
      return options.respond?.(requests.length - 1, init.signal) ?? imageResponse()
    },
  })
  return { fetchImage, queries, requests }
}

function trackedBody(headers: HeadersInit, status = 200) {
  let canceled = false
  let reads = 0
  const body = new ReadableStream<Uint8Array>(
    {
      pull() {
        reads++
      },
      cancel() {
        canceled = true
      },
    },
    { highWaterMark: 0 },
  )
  return {
    response: new Response(body, { headers, status }),
    state: () => ({ canceled, reads }),
  }
}

test('validates and pins every hop, preserving the HTTP host and TLS identity only', async () => {
  const first = trackedBody({ Location: '/abc?v=1#fragment', 'Set-Cookie': 'x=1' }, 302)
  const second = trackedBody({ Location: 'https://cdn.example.com/final' }, 308)
  const { fetchImage, queries, requests } = fixture({
    addresses: async (hostname) => [hostname === 'cdn.example.com' ? PUBLIC_V6 : PUBLIC_V4],
    respond: (index) => [first.response, second.response][index] ?? imageResponse(),
  })
  expect(await fetchImage(IMAGE_URL, new AbortController().signal)).toEqual({ bytes: PNG })
  expect(queries).toEqual(['images.example.com', 'images.example.com', 'cdn.example.com'])
  expect(first.state()).toEqual({ canceled: true, reads: 0 })
  expect(second.state()).toEqual({ canceled: true, reads: 0 })
  expect(requests.map((request) => request.url)).toEqual([
    `https://${PUBLIC_V4}/image`,
    `https://${PUBLIC_V4}/abc?v=1`,
    `https://[${PUBLIC_V6}]/final`,
  ])
  for (const [index, request] of requests.entries()) {
    const host = index === 2 ? 'cdn.example.com' : 'images.example.com'
    expect(request.options).toMatchObject({
      method: 'GET',
      proxy: false,
      redirect: 'manual',
      credentials: 'omit',
      decompress: false,
      keepalive: false,
      tls: { serverName: host, rejectUnauthorized: true },
    })
    const headers = new Headers(request.options?.headers)
    expect(headers.get('host')).toBe(host)
    expect(headers.get('accept-encoding')).toBe('identity')
    expect(headers.has('cookie')).toBe(false)
    expect(headers.has('authorization')).toBe(false)
  }
})

test('rejects unsafe URL schemes, credentials, ports, local names and nonpublic IP literals', async () => {
  const { fetchImage, queries, requests } = fixture()
  for (const input of [
    'not a URL',
    'file:///tmp/image.png',
    'ftp://images.example.com/image.png',
    'https://user:password@images.example.com/image.png',
    'http://images.example.com:8000/image.png',
    'http://printer.local/image.png',
    'http://localhost./image.png',
    'http://127.1/image.png',
    'http://2130706433/image.png',
    'http://0xa9fea9fe/image.png',
    'http://[::ffff:7f00:1]/image.png',
    'http://[::1]/image.png',
    `https://images.example.com/${'a'.repeat(4096)}`,
  ]) {
    expect(await fetchImage(input, new AbortController().signal)).toBeUndefined()
  }
  expect(queries).toEqual([])
  expect(requests).toEqual([])
})

test('fails closed for DNS answer sets containing any nonpublic or malformed address', async () => {
  for (const rejected of [
    '0.0.0.0',
    '10.0.0.1',
    '100.64.0.1',
    '168.63.129.16',
    '169.254.169.254',
    '172.16.0.1',
    '192.168.0.1',
    '198.18.0.1',
    '203.0.113.1',
    '239.0.0.1',
    '240.0.0.1',
    '::',
    '::ffff:192.168.1.1',
    '64:ff9b::a00:1',
    '2001::1',
    '2001:db8::1',
    '2002:a00:1::',
    'fc00::1',
    'fe80::1',
    'ff00::1',
    'invalid',
  ]) {
    const { fetchImage, requests } = fixture({ addresses: async () => [PUBLIC_V4, rejected] })
    expect(await fetchImage(IMAGE_URL, new AbortController().signal)).toBeUndefined()
    expect(requests).toEqual([])
  }
})

test('revalidates DNS after a same-origin redirect', async () => {
  const rebound = fixture({
    addresses: async () => [rebound.queries.length === 1 ? PUBLIC_V4 : '127.0.0.1'],
    respond: () => new Response(null, { status: 302, headers: { Location: '/new' } }),
  })
  expect(await rebound.fetchImage(IMAGE_URL, new AbortController().signal)).toBeUndefined()
  expect(rebound.queries).toHaveLength(2)
  expect(rebound.requests).toHaveLength(1)
})

test('caps redirect chains and cancels a response with an unusable Location', async () => {
  const loop = fixture({
    respond: () => new Response(null, { status: 302, headers: { Location: '/loop' } }),
  })
  expect(await loop.fetchImage(IMAGE_URL, new AbortController().signal)).toBeUndefined()
  expect(loop.requests).toHaveLength(4)

  const redirect = trackedBody({ Location: 'http://127.0.0.1' }, 302)
  const unsafe = fixture({ respond: () => redirect.response })
  expect(
    await unsafe.fetchImage('http://images.example.com', new AbortController().signal),
  ).toBeUndefined()
  expect(unsafe.requests).toHaveLength(1)
  expect(redirect.state()).toEqual({ canceled: true, reads: 0 })
})

test('cancels unsupported MIME, status, encoding and length without reading the body', async () => {
  for (const body of [
    trackedBody({}),
    trackedBody({ 'Content-Type': 'text/html', 'Content-Length': '524289' }),
    trackedBody({ 'Content-Type': 'text/html', 'Content-Encoding': 'gzip' }),
    trackedBody({ 'Content-Type': 'image/svg+xml' }),
    trackedBody({ 'Content-Type': 'image/png', 'Content-Length': '5242881' }),
    trackedBody({ 'Content-Type': 'image/png', 'Content-Length': '1e2' }),
    trackedBody({ 'Content-Type': 'image/png', 'Content-Encoding': 'gzip' }),
    trackedBody({ 'Content-Type': 'image/png' }, 206),
  ]) {
    const { fetchImage } = fixture({ respond: () => body.response })
    expect(await fetchImage(IMAGE_URL, new AbortController().signal)).toBeUndefined()
    expect(body.state()).toEqual({ canceled: true, reads: 0 })
  }
})

function pageResponse(head: string): Response {
  return new Response(`<html><head>${head}</head><body></body></html>`, {
    headers: { 'Content-Type': 'Text/HTML; charset=utf-8' },
  })
}

test('follows a cross-origin Open Graph thumbnail through the pinned image fetch', async () => {
  const { fetchImage, queries, requests } = fixture({
    addresses: async (hostname) => [hostname === 'pic.hishi.icu' ? PUBLIC_V6 : PUBLIC_V4],
    respond: (index) =>
      index === 0
        ? pageResponse(`
          <!-- <meta property="og:image" content="/comment.png"> -->
          <script>const markup = '<meta property="og:image" content="/script.png">'</script>
          <meta name="twitter:image" content="/fallback.png">
          <meta content="https://pic.hishi.icu/thumb.webp?w=311&amp;h=308" property="og:image">
        `)
        : imageResponse(),
  })
  const url = 'https://img.hishi.icu/post/N6GO5CjxdNnXVHNgnGbpRQ'
  expect(await fetchImage(url, new AbortController().signal)).toEqual({ bytes: PNG })
  expect(queries).toEqual(['img.hishi.icu', 'pic.hishi.icu'])
  expect(requests.map((request) => request.url)).toEqual([
    `https://${PUBLIC_V4}/post/N6GO5CjxdNnXVHNgnGbpRQ`,
    `https://[${PUBLIC_V6}]/thumb.webp?w=311&h=308`,
  ])
  expect(requests[1]?.options).toMatchObject({
    headers: { Host: 'pic.hishi.icu' },
    tls: { serverName: 'pic.hishi.icu', rejectUnauthorized: true },
    redirect: 'manual',
    credentials: 'omit',
  })
})

test('ignores HTML pages from non-image websites like DonatePay without reading the body', async () => {
  for (const url of [
    'https://donatepay.ru/don/streamer',
    'https://new.donatepay.ru/@streamer',
    'https://x.com/WallisDev/status/2122209087303700938',
    'https://example.com/article',
  ]) {
    const html = trackedBody({ 'Content-Type': 'text/html; charset=utf-8' })
    const { fetchImage, requests } = fixture({ respond: () => html.response })
    expect(await fetchImage(url, new AbortController().signal)).toBeUndefined()
    expect(requests).toHaveLength(1)
    expect(html.state()).toEqual({ canceled: true, reads: 0 })
  }
})

test('ignores compact summary cards on allowed image hosts without downloading them', async () => {
  const { fetchImage, requests } = fixture({
    respond: (index) =>
      index === 0
        ? pageResponse(`
            <meta property="og:image" content="https://i.imgur.com/avatar.jpg">
            <meta name="twitter:card" content="summary">
          `)
        : imageResponse(),
  })
  expect(
    await fetchImage('https://imgur.com/user/someone', new AbortController().signal),
  ).toBeUndefined()
  expect(requests).toHaveLength(1)
})

test('ignores plain Telegram channel/user links without reading HTML', async () => {
  const html = trackedBody({ 'Content-Type': 'text/html; charset=utf-8' })
  const { fetchImage, requests } = fixture({ respond: () => html.response })
  expect(await fetchImage('https://t.me/durov', new AbortController().signal)).toBeUndefined()
  expect(requests).toHaveLength(1)
  expect(html.state()).toEqual({ canceled: true, reads: 0 })
})

test('falls back to channel avatar for text-only Telegram posts', async () => {
  const { fetchImage, requests } = fixture({
    respond: (index) =>
      [
        pageResponse(`
          <meta property="og:title" content="Pavel Durov">
          <meta property="og:description" content="Text-only post.">
          <meta name="twitter:card" content="summary">
        `),
        pageResponse(`
          <meta property="og:title" content="Pavel Durov">
          <meta property="og:image" content="https://cdn4.telesco.pe/file/avatar.jpg">
          <meta name="twitter:card" content="summary">
        `),
      ][index] ?? imageResponse(),
  })
  expect(await fetchImage('https://t.me/durov/568', new AbortController().signal)).toEqual({
    bytes: PNG,
    title: 'Pavel Durov',
    description: 'Text-only post.',
    avatar: true,
  })
  expect(requests).toHaveLength(4)
})

test('preserves line breaks in Telegram post captions', async () => {
  const { fetchImage } = fixture({
    respond: (index) =>
      index === 0
        ? pageResponse(`
            <meta property="og:image" content="/post.jpg">
            <meta property="og:description" content="First line.&#10;&#10;Second line &amp; more.">
          `)
        : imageResponse(),
  })
  expect(await fetchImage('https://t.me/durov/568', new AbortController().signal)).toEqual({
    bytes: PNG,
    description: 'First line.\n\nSecond line & more.',
  })
})

test('classifies only public Telegram post links and known image hosts', () => {
  for (const url of [
    'https://t.me/durov/568',
    'https://t.me/durov/568?single',
    'http://www.telegram.me/some_group/42',
  ]) {
    expect(isTelegramPostUrl(url)).toBe(true)
    expect(isTelegramPreviewUrl(url)).toBe(true)
    expect(isTelegramHostUrl(url)).toBe(true)
  }
  for (const url of [
    'https://t.me/durov',
    'http://www.telegram.me/some_group',
    'https://t.me/+inviteHash',
    'https://t.me/durov/notanumber',
    'https://t.me/c/1234567890/1',
    'https://t.me/s/durov',
    'https://t.me/joinchat/abc',
    'https://t.me/durov/1/2',
  ]) {
    expect(isTelegramPostUrl(url)).toBe(false)
    expect(isTelegramPreviewUrl(url)).toBe(false)
    expect(isTelegramHostUrl(url)).toBe(true)
  }
  for (const url of ['https://example.com/durov', 'not a url']) {
    expect(isTelegramPostUrl(url)).toBe(false)
    expect(isTelegramHostUrl(url)).toBe(false)
  }
  for (const url of [
    'https://imgur.com/a/abc',
    'https://m.imgur.com/abc',
    'https://prnt.sc/abc123',
    'https://gyazo.com/abc123',
    'https://ibb.co/abc123',
    'https://img.hishi.icu/post/1',
  ]) {
    expect(isImagePageUrl(url)).toBe(true)
  }
  for (const url of [
    'https://donatepay.ru/don/streamer',
    'https://notimgur.com/abc',
    'https://t.me/durov',
    'https://example.com/page',
  ]) {
    expect(isImagePageUrl(url)).toBe(false)
  }
})

test('keeps image host cards reached through short links', async () => {
  const { fetchImage, queries } = fixture({
    respond: (index) =>
      [
        new Response(null, {
          status: 301,
          headers: { Location: 'https://imgur.com/abc123' },
        }),
        pageResponse(`
          <meta property="og:image" content="https://i.imgur.com/abc123.png">
          <meta name="twitter:card" content="summary_large_image">
        `),
      ][index] ?? imageResponse(),
  })
  expect(await fetchImage('https://t.co/short', new AbortController().signal)).toEqual({
    bytes: PNG,
  })
  expect(queries).toEqual(['t.co', 'imgur.com', 'i.imgur.com'])
})

test('resolves Twitter metadata against the final page URL without following a second HTML page', async () => {
  const html = trackedBody({ 'Content-Type': 'text/html' })
  const { fetchImage, requests } = fixture({
    respond: (index) =>
      [
        new Response(null, { status: 302, headers: { Location: '/posts/show' } }),
        pageResponse(`<meta name='twitter:image' content='thumb.png'>`),
        html.response,
      ][index] ?? imageResponse(),
  })
  expect(await fetchImage('https://imgur.com/image', new AbortController().signal)).toBeUndefined()
  expect(requests.map((request) => request.url)).toEqual([
    `https://${PUBLIC_V4}/image`,
    `https://${PUBLIC_V4}/posts/show`,
    `https://${PUBLIC_V4}/posts/thumb.png`,
  ])
  expect(html.state()).toEqual({ canceled: true, reads: 0 })
})

test('applies the same DNS and redirect budget to metadata images', async () => {
  const denied = fixture({
    addresses: async (hostname) => (hostname === 'cdn.example.com' ? [] : [PUBLIC_V4]),
    respond: () => pageResponse('<meta property=og:image content=https://cdn.example.com/a>'),
  })
  expect(
    await denied.fetchImage('https://imgur.com/image', new AbortController().signal),
  ).toBeUndefined()
  expect(denied.queries).toEqual(['imgur.com', 'cdn.example.com'])
  expect(denied.requests).toHaveLength(1)

  const redirected = fixture({
    respond: (index) =>
      index === 2
        ? pageResponse('<meta property=og:image content=/thumbnail>')
        : new Response(null, { status: 302, headers: { Location: `/step-${index}` } }),
  })
  expect(
    await redirected.fetchImage('https://imgur.com/image', new AbortController().signal),
  ).toBeUndefined()
  expect(redirected.requests).toHaveLength(5)
})

test('rejects oversized streaming HTML without fetching its metadata image', async () => {
  const chunk = new TextEncoder().encode(
    `<head><meta property=og:image content=/thumbnail></head>${' '.repeat(512 * 1024)}`,
  )
  let canceled = false
  const stream = new ReadableStream<Uint8Array>({
    pull(controller) {
      controller.enqueue(chunk)
    },
    cancel() {
      canceled = true
    },
  })
  const { fetchImage, requests } = fixture({
    respond: () => new Response(stream, { headers: { 'Content-Type': 'text/html' } }),
  })
  expect(await fetchImage('https://imgur.com/image', new AbortController().signal)).toBeUndefined()
  expect(requests).toHaveLength(1)
  expect(canceled).toBe(true)
})

test('rejects mismatched image content before further reads', async () => {
  let reads = 0
  let canceled = false
  const body = new ReadableStream<Uint8Array>(
    {
      pull(controller) {
        reads++
        controller.enqueue(new TextEncoder().encode('<html>Not an image</html>'))
      },
      cancel() {
        canceled = true
      },
    },
    { highWaterMark: 0 },
  )
  const { fetchImage } = fixture({
    respond: () => new Response(body, { headers: { 'Content-Type': 'image/png' } }),
  })
  expect(await fetchImage(IMAGE_URL, new AbortController().signal)).toBeUndefined()
  expect(reads).toBe(1)
  expect(canceled).toBe(true)
})

test('enforces the streaming byte budget without Content-Length', async () => {
  let canceled = false
  const chunk = new Uint8Array(1024 * 1024)
  chunk.set(PNG)
  const body = new ReadableStream<Uint8Array>({
    pull(controller) {
      controller.enqueue(chunk)
    },
    cancel() {
      canceled = true
    },
  })
  const { fetchImage } = fixture({
    respond: () => new Response(body, { headers: { 'Content-Type': 'image/png' } }),
  })
  expect(await fetchImage(IMAGE_URL, new AbortController().signal)).toBeUndefined()
  expect(canceled).toBe(true)
})

test('reads telegram caption only from the requested post', async () => {
  const { parseTelegramCaption } = await import('../src/services/chat/image-preview')
  const html = `
    <div class="tgme_widget_message" data-post="chan/1"><div class="tgme_widget_message_photo"></div></div>
    <div class="tgme_widget_message" data-post="chan/2"><div class="tgme_widget_message_text js-message_text">wrong</div></div>
  `
  expect(parseTelegramCaption(html, 'chan/1')).toEqual([])
  expect(
    parseTelegramCaption(html, 'chan/2')
      .map((token) => token.text)
      .join(''),
  ).toBe('wrong')
})

test('trims telegram caption to preview limit', async () => {
  const { parseTelegramCaption } = await import('../src/services/chat/image-preview')
  const longText = 'a'.repeat(750)
  const html = `
    <div class="tgme_widget_message" data-post="chan/1"><div class="tgme_widget_message_text js-message_text">${longText}</div></div>
  `
  const tokens = parseTelegramCaption(html, 'chan/1')
  const text = tokens.map((token) => token.text).join('')
  expect(Array.from(text).length).toBe(701)
  expect(text.endsWith('…')).toBe(true)
})

test('returns no image after abort, DNS failure or transport failure', async () => {
  const failedDns = fixture({ addresses: () => Promise.reject(new Error('DNS failed')) })
  expect(await failedDns.fetchImage(IMAGE_URL, new AbortController().signal)).toBeUndefined()
  expect(failedDns.requests).toEqual([])
  const failedTransport = fixture({ respond: () => Promise.reject(new Error('HTTP failed')) })
  expect(await failedTransport.fetchImage(IMAGE_URL, new AbortController().signal)).toBeUndefined()
  expect(failedTransport.requests).toHaveLength(1)

  const caller = new AbortController()
  const canceledDns = fixture({
    addresses: async (_hostname, signal) => {
      caller.abort()
      expect(signal.aborted).toBe(true)
      return [PUBLIC_V4]
    },
  })
  expect(await canceledDns.fetchImage(IMAGE_URL, caller.signal)).toBeUndefined()
  expect(canceledDns.requests).toEqual([])
  expect(await canceledDns.fetchImage(IMAGE_URL, caller.signal)).toBeUndefined()
  expect(canceledDns.queries).toHaveLength(1)
})
