/* eslint-disable no-await-in-loop -- Redirects and bounded stream reads are sequential. */
import { Resolver } from 'node:dns/promises'
import { BlockList, isIP } from 'node:net'

import { decodeHTMLAttribute } from 'entities'

import { parseTelegramCaption, type CaptionToken } from './chat-link-caption'

const MAX_URL_LENGTH = 4096
const MAX_IMAGE_BYTES = 5 * 1024 * 1024
const MAX_PAGE_BYTES = 512 * 1024
const MAX_REDIRECTS = 3
const TIMEOUT_MS = 5000
const REDIRECT_STATUSES = new Set([301, 302, 303, 307, 308])
const IMAGE_TYPES = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp'])
const PAGE_TYPE = 'text/html'
const IMAGE_METADATA = [
  'og:image:secure_url',
  'og:image',
  'og:image:url',
  'twitter:image',
  'twitter:image:src',
]
const TITLE_METADATA = ['og:title', 'twitter:title']
const DESCRIPTION_METADATA = ['og:description', 'twitter:description']
const TELEGRAM_HOSTS = new Set(['t.me', 'www.t.me', 'telegram.me', 'www.telegram.me'])
const TELEGRAM_POST_ID = /^\d+$/u
const TELEGRAM_RESERVED = new Set([
  'c',
  's',
  'i',
  'iv',
  'joinchat',
  'addstickers',
  'proxy',
  'share',
  'confirmphone',
  'set-language',
  'privacy',
  'faq',
  'blog',
])
// Dedicated image/GIF hosts whose HTML pages wrap a single image via Open Graph / Twitter metadata.
// Direct image responses (`Content-Type: image/*`) are accepted from any public host without this list.
const IMAGE_PAGE_HOSTS: readonly string[] = [
  'imgur.com',
  'imgur.io',
  'prnt.sc',
  'prntscr.com',
  'gyazo.com',
  'ibb.co',
  'imgbb.com',
  'postimg.cc',
  'postimages.org',
  'imgbox.com',
  'imgchest.com',
  'lensdump.com',
  'freeimage.host',
  'pixhost.to',
  'paste.pics',
  'snipboard.io',
  'tenor.com',
  'giphy.com',
  'img.hishi.icu',
  'kappa.lol',
  'nuuls.com',
  'yapx.ru',
  'fastpic.org',
  'fastpic.ru',
  'radikal.cloud',
  'radikal.host',
  'wampi.ru',
  'joxi.ru',
  'joxi.net',
  'flickr.com',
  'flic.kr',
]
const IMAGE_ACCEPT = [...IMAGE_TYPES].join(', ')
const PAGE_ACCEPT = `${IMAGE_ACCEPT}, ${PAGE_TYPE};q=0.9`
const DNS_NAME =
  /^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/u
const LOCAL_SUFFIX = /\.(?:localhost|local|internal|home\.arpa|onion|invalid|test|example)$/u

interface ChatImageNetwork {
  resolveAddresses: (hostname: string, signal: AbortSignal) => Promise<readonly string[]>
  fetch: (url: URL, options: BunFetchRequestInit) => Promise<Response>
}

export interface ChatImageFetchResult {
  bytes: Uint8Array
  title?: string
  description?: string
  caption?: CaptionToken[]
  avatar?: boolean
}

interface LinkTarget {
  image?: URL
  title?: string
  description?: string
}

function matchesHost(hostname: string, domain: string): boolean {
  return hostname === domain || hostname.endsWith(`.${domain}`)
}

export function isImagePageUrl(input: string | URL): boolean {
  const url = typeof input === 'string' ? URL.parse(input) : input
  if (!url) return false
  const hostname = url.hostname.toLowerCase().replace(/\.$/u, '')
  return IMAGE_PAGE_HOSTS.some((domain) => matchesHost(hostname, domain))
}

function telegramPath(input: string): string[] | undefined {
  const url = URL.parse(input)
  if (!url || !TELEGRAM_HOSTS.has(url.hostname.toLowerCase())) return undefined
  const segments = url.pathname.split('/').filter(Boolean)
  if (segments.length === 0 || segments.length > 2) return undefined
  const first = segments[0]
  if (!first || TELEGRAM_RESERVED.has(first.toLowerCase())) return undefined
  return segments
}

export function isTelegramHostUrl(input: string): boolean {
  const url = URL.parse(input)
  return url !== null && TELEGRAM_HOSTS.has(url.hostname.toLowerCase())
}

/** Public Telegram post links (`t.me/<channel>/<postId>`); plain channel/user links are excluded. */
export function isTelegramPostUrl(input: string): boolean {
  const segments = telegramPath(input)
  return segments?.length === 2 && TELEGRAM_POST_ID.test(segments[1] ?? '')
}

export function isTelegramPreviewUrl(input: string): boolean {
  return isTelegramPostUrl(input)
}

function allowsPageMetadata(url: URL, avatarFallbackTried: boolean): boolean {
  return avatarFallbackTried || isTelegramPostUrl(url.href) || isImagePageUrl(url)
}

function telegramInstantView(input: string): { url: URL; postKey: string } | undefined {
  const segments = telegramPath(input)
  if (!segments || segments.length !== 2) return undefined
  const username = segments[0]
  const postId = segments[1]
  if (!username || !postId || !TELEGRAM_POST_ID.test(postId)) return undefined
  const url = parseTarget(
    `https://t.me/s/${encodeURIComponent(username)}/${encodeURIComponent(postId)}`,
  )
  return url ? { url, postKey: `${username}/${postId}` } : undefined
}

function metaText(content: string): string | undefined {
  const text = decodeHTMLAttribute(content)
    .replace(/\r\n?/gu, '\n')
    .replace(/[^\S\n]+/gu, ' ')
    .split('\n')
    .map((line) => line.trim())
    .join('\n')
    .replace(/\n{3,}/gu, '\n\n')
    .trim()
  return text || undefined
}

const blocked = new BlockList()
// IPv4 special-purpose networks, multicast, reserved space, and Azure platform services.
const blockedV4: ReadonlyArray<[string, number]> = [
  ['0.0.0.0', 8],
  ['10.0.0.0', 8],
  ['100.64.0.0', 10],
  ['127.0.0.0', 8],
  ['169.254.0.0', 16],
  ['172.16.0.0', 12],
  ['168.63.129.16', 32],
  ['192.0.0.0', 24],
  ['192.0.2.0', 24],
  ['192.31.196.0', 24],
  ['192.52.193.0', 24],
  ['192.88.99.0', 24],
  ['192.168.0.0', 16],
  ['192.175.48.0', 24],
  ['198.18.0.0', 15],
  ['198.51.100.0', 24],
  ['203.0.113.0', 24],
  ['224.0.0.0', 3],
]
for (const [address, prefix] of blockedV4) blocked.addSubnet(address, prefix, 'ipv4')

const globalV6 = new BlockList()
globalV6.addSubnet('2000::', 3, 'ipv6')
// Exclude special assignments even inside global unicast (including Teredo and 6to4).
const blockedV6: ReadonlyArray<[string, number]> = [
  ['2001::', 23],
  ['2001:db8::', 32],
  ['2002::', 16],
  ['2620:4f:8000::', 48],
  ['3fff::', 20],
]
for (const [address, prefix] of blockedV6) blocked.addSubnet(address, prefix, 'ipv6')

function isPublicAddress(address: string): boolean {
  const family = isIP(address)
  if (family === 4) return !blocked.check(address, 'ipv4')
  if (family !== 6 || address.includes('%')) return false
  return globalV6.check(address, 'ipv6') && !blocked.check(address, 'ipv6')
}

function addressHost(url: URL): string {
  return url.hostname.startsWith('[') ? url.hostname.slice(1, -1) : url.hostname
}

function parseTarget(input: string, base?: URL): URL | undefined {
  if (input.length > MAX_URL_LENGTH) return undefined
  const url = URL.parse(input, base)
  if (
    !url ||
    url.href.length > MAX_URL_LENGTH ||
    (url.protocol !== 'https:' && url.protocol !== 'http:') ||
    url.username ||
    url.password ||
    url.port
  )
    return undefined

  if (!isIP(addressHost(url))) {
    const hostname = url.hostname.replace(/\.$/u, '')
    if (hostname.length > 253 || !DNS_NAME.test(hostname) || LOCAL_SUFFIX.test(`.${hostname}`))
      return undefined
    url.hostname = hostname
  }
  url.hash = ''
  return url
}

function emptyOnNoData(error: unknown): string[] {
  if (
    typeof error === 'object' &&
    error !== null &&
    'code' in error &&
    (error.code === 'ENODATA' || error.code === 'ENOTFOUND')
  )
    return []
  throw error
}

async function resolveAddresses(hostname: string, signal: AbortSignal): Promise<string[]> {
  signal.throwIfAborted()
  const resolver = new Resolver()
  const cancel = () => resolver.cancel()
  signal.addEventListener('abort', cancel, { once: true })
  try {
    const fqdn = `${hostname}.`
    const [ipv4, ipv6] = await Promise.all([
      resolver.resolve4(fqdn).catch(emptyOnNoData),
      resolver.resolve6(fqdn).catch(emptyOnNoData),
    ])
    return [...ipv4, ...ipv6]
  } finally {
    resolver.cancel()
    signal.removeEventListener('abort', cancel)
  }
}

function startsWith(bytes: Uint8Array, signature: readonly number[], offset = 0): boolean {
  return signature.every((byte, index) => bytes[offset + index] === byte)
}

function matchesImageType(bytes: Uint8Array, type: string): boolean {
  switch (type) {
    case 'image/png':
      return startsWith(bytes, [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])
    case 'image/jpeg':
      return startsWith(bytes, [0xff, 0xd8, 0xff])
    case 'image/gif':
      return (
        startsWith(bytes, [0x47, 0x49, 0x46, 0x38]) &&
        (bytes[4] === 0x37 || bytes[4] === 0x39) &&
        bytes[5] === 0x61
      )
    case 'image/webp':
      return (
        startsWith(bytes, [0x52, 0x49, 0x46, 0x46]) &&
        startsWith(bytes, [0x57, 0x45, 0x42, 0x50], 8)
      )
    default:
      return false
  }
}

async function readBody(
  response: Response,
  signal: AbortSignal,
  limit: number,
  imageType?: string,
): Promise<Uint8Array | undefined> {
  const minBytes = imageType === undefined ? 1 : 12
  const encoding = response.headers.get('content-encoding')?.trim().toLowerCase()
  const contentLength = response.headers.get('content-length')
  const expected = contentLength === null ? undefined : Number(contentLength)
  if (
    response.status !== 200 ||
    !response.body ||
    (encoding && encoding !== 'identity') ||
    (contentLength !== null && !/^\d+$/u.test(contentLength)) ||
    (expected !== undefined && (expected < minBytes || expected > limit))
  )
    return undefined

  const reader = response.body.getReader()
  let bytes = new Uint8Array(0)
  let length = 0
  try {
    for (;;) {
      const { value, done } = await reader.read()
      signal.throwIfAborted()
      if (done) break
      const end = length + value.byteLength
      if (end > (expected ?? limit)) return undefined
      if (end > bytes.length) {
        const expanded = new Uint8Array(
          Math.min(expected ?? limit, Math.max(end, bytes.length * 2, 16 * 1024)),
        )
        expanded.set(bytes)
        bytes = expanded
      }
      bytes.set(value, length)
      if (
        imageType !== undefined &&
        length < 12 &&
        end >= 12 &&
        !matchesImageType(bytes, imageType)
      )
        return undefined
      length = end
    }
    if (length < minBytes || (expected !== undefined && length !== expected)) return undefined
    return bytes.subarray(0, length)
  } finally {
    reader.cancel().catch(() => {})
    reader.releaseLock()
  }
}

async function fetchPinnedPage(
  url: URL,
  network: ChatImageNetwork,
  signal: AbortSignal,
): Promise<Uint8Array | undefined> {
  const hostname = addressHost(url)
  const addresses = isIP(hostname) ? [hostname] : await network.resolveAddresses(hostname, signal)
  const address = addresses[0]
  if (!address || !addresses.every(isPublicAddress)) return undefined
  signal.throwIfAborted()
  const pinned = new URL(url)
  pinned.hostname = isIP(address) === 6 ? `[${address}]` : address
  const response = await network.fetch(pinned, {
    method: 'GET',
    headers: {
      Host: url.host,
      Accept: `${PAGE_TYPE};q=0.9`,
      'Accept-Encoding': 'identity',
    },
    tls: { serverName: isIP(hostname) ? undefined : hostname, rejectUnauthorized: true },
    proxy: false,
    credentials: 'omit',
    redirect: 'manual',
    decompress: false,
    keepalive: false,
    signal,
  })
  try {
    const type = response.headers.get('content-type')?.split(';', 1)[0]?.trim().toLowerCase()
    if (response.status !== 200 || type !== PAGE_TYPE) return undefined
    return await readBody(response, signal, MAX_PAGE_BYTES)
  } finally {
    response.body?.cancel().catch(() => {})
  }
}

function telegramPostPhoto(html: string, postKey: string): string | undefined {
  const marker = `data-post="${postKey}"`
  const start = html.indexOf(marker)
  if (start < 0) return undefined
  const next = html.indexOf('data-post="', start + marker.length)
  const section = html.slice(start, next > start ? next : start + 128 * 1024)
  const match = section.match(
    /tgme_widget_message_photo_wrap[^>]*background-image:url\('([^']+)'\)/u,
  )
  return match?.[1]
}

interface TelegramInstantViewData {
  caption?: CaptionToken[]
  photo?: string
}

async function fetchTelegramInstantViewData(
  input: string,
  network: ChatImageNetwork,
  signal: AbortSignal,
): Promise<TelegramInstantViewData | undefined> {
  const instant = telegramInstantView(input)
  if (!instant) return undefined
  const bytes = await fetchPinnedPage(instant.url, network, signal)
  if (!bytes) return undefined
  const html = new TextDecoder().decode(bytes)
  const caption = parseTelegramCaption(html, instant.postKey)
  const photo = telegramPostPhoto(html, instant.postKey)
  return {
    ...(caption.length > 0 ? { caption } : {}),
    ...(photo ? { photo } : {}),
  }
}

function readLinkTarget(bytes: Uint8Array, pageUrl: URL, allowSummaryCard = false): LinkTarget {
  const images = new Map<string, URL>()
  const texts = new Map<string, string>()
  let cardType: string | undefined
  new HTMLRewriter()
    .on('head meta', {
      element(meta) {
        const key = decodeHTMLAttribute(
          meta.getAttribute('property') ?? meta.getAttribute('name') ?? '',
        )
          .trim()
          .toLowerCase()
        const content = meta.getAttribute('content')
        if (!content) return
        if (key === 'twitter:card') {
          cardType ??= decodeHTMLAttribute(content).trim().toLowerCase() || undefined
          return
        }
        const value = metaText(content)
        if (!value) return
        if (IMAGE_METADATA.includes(key) && !images.has(key)) {
          const target = parseTarget(value, pageUrl)
          if (target && target.href !== pageUrl.href) images.set(key, target)
          return
        }
        if ((TITLE_METADATA.includes(key) || DESCRIPTION_METADATA.includes(key)) && !texts.has(key))
          texts.set(key, value)
      },
    })
    .transform(new TextDecoder().decode(bytes))
  const target: LinkTarget = {}
  // Compact link cards usually mean an avatar or site logo rather than attached media.
  // Telegram marks even media posts as `summary`, so post pages (and their avatar fallback)
  // still read `og:image`.
  if (cardType !== 'summary' || allowSummaryCard) {
    for (const key of IMAGE_METADATA) {
      const image = images.get(key)
      if (image) {
        target.image = image
        break
      }
    }
  }
  for (const key of TITLE_METADATA) {
    const title = texts.get(key)
    if (title) {
      target.title = title
      break
    }
  }
  for (const key of DESCRIPTION_METADATA) {
    const description = texts.get(key)
    if (description) {
      target.description = description
      break
    }
  }
  return target
}

export function createChatImageFetcher(network: ChatImageNetwork) {
  return async (
    input: string,
    callerSignal: AbortSignal,
  ): Promise<ChatImageFetchResult | undefined> => {
    const requestLifetime = new AbortController()
    const signal = AbortSignal.any([
      callerSignal,
      requestLifetime.signal,
      AbortSignal.timeout(TIMEOUT_MS),
    ])
    try {
      let url = parseTarget(input)
      let redirects = 0
      let allowPage = true
      let avatar = false
      let avatarFallbackTried = false
      let telegramPostSource: string | undefined
      let instantData: TelegramInstantViewData | undefined
      let title: string | undefined
      let description: string | undefined
      while (url) {
        signal.throwIfAborted()
        const hostname = addressHost(url)
        const addresses = isIP(hostname)
          ? [hostname]
          : await network.resolveAddresses(hostname, signal)
        const address = addresses[0]
        if (!address || !addresses.every(isPublicAddress)) return undefined
        signal.throwIfAborted()

        const pageAllowed = allowPage && allowsPageMetadata(url, avatarFallbackTried)
        // Dial the checked IP, but preserve the origin for HTTP routing and TLS verification.
        const pinned = new URL(url)
        pinned.hostname = isIP(address) === 6 ? `[${address}]` : address
        const response = await network.fetch(pinned, {
          method: 'GET',
          headers: {
            Host: url.host,
            Accept: pageAllowed ? PAGE_ACCEPT : IMAGE_ACCEPT,
            'Accept-Encoding': 'identity',
          },
          tls: { serverName: isIP(hostname) ? undefined : hostname, rejectUnauthorized: true },
          proxy: false,
          credentials: 'omit',
          redirect: 'manual',
          decompress: false,
          keepalive: false,
          signal,
        })
        try {
          if (REDIRECT_STATUSES.has(response.status)) {
            const location = response.headers.get('location')
            if (!location || redirects >= MAX_REDIRECTS) return undefined
            redirects++
            url = parseTarget(location, url)
            continue
          }

          const type = response.headers.get('content-type')?.split(';', 1)[0]?.trim().toLowerCase()
          if (type && IMAGE_TYPES.has(type)) {
            const bytes = await readBody(response, signal, MAX_IMAGE_BYTES, type)
            if (!bytes) return undefined
            const result: ChatImageFetchResult = {
              bytes,
              ...(title ? { title } : {}),
              ...(description ? { description } : {}),
              ...(avatar ? { avatar: true } : {}),
            }
            const captionSignal = AbortSignal.any([callerSignal, AbortSignal.timeout(TIMEOUT_MS)])
            instantData ??= await fetchTelegramInstantViewData(
              telegramPostSource ?? input,
              network,
              captionSignal,
            ).catch(() => undefined)
            const caption = instantData?.caption
            return caption ? { ...result, caption } : result
          }
          if (!pageAllowed || type !== PAGE_TYPE) return undefined

          const bytes = await readBody(response, signal, MAX_PAGE_BYTES)
          const isPostPage = isTelegramPostUrl(url.href)
          if (isPostPage) telegramPostSource = url.href
          const target = bytes
            ? readLinkTarget(bytes, url, isPostPage || avatarFallbackTried)
            : undefined
          if (!avatarFallbackTried) {
            title = target?.title
            description = target?.description
          } else {
            title ??= target?.title
            description ??= target?.description
          }
          url = target?.image
          allowPage = false
          const postSource = telegramPostSource ?? input
          if (url && !avatarFallbackTried) {
            const post = telegramInstantView(postSource)
            if (post) {
              instantData ??= await fetchTelegramInstantViewData(postSource, network, signal).catch(
                () => undefined,
              )
              const fullPhoto = instantData?.photo
                ? parseTarget(instantData.photo, post.url)
                : undefined
              if (fullPhoto) url = fullPhoto
            }
          }
          if (!url && !avatarFallbackTried) {
            const post = telegramInstantView(postSource)
            const channel = post?.postKey.split('/')[0]
            const channelUrl = channel
              ? parseTarget(`https://t.me/${encodeURIComponent(channel)}`)
              : undefined
            if (channelUrl) {
              avatarFallbackTried = true
              avatar = true
              url = channelUrl
              allowPage = true
            }
          }
        } finally {
          response.body?.cancel().catch(() => {})
        }
      }
    } catch {
      // Invalid DNS, TLS, HTTP responses, network failures and cancellation mean no preview.
    } finally {
      requestLifetime.abort()
    }
    return undefined
  }
}

const fetchImage = createChatImageFetcher({ fetch, resolveAddresses })

export async function fetchChatImage(
  url: string,
  signal: AbortSignal,
): Promise<ChatImageFetchResult | undefined> {
  return fetchImage(url, signal)
}
