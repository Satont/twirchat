import { TWITCH_LOGIN_PATTERN } from '@twirchat/shared/twitch-identity'
import type { Platform } from '@twirchat/shared/types'

export interface ParsedChannelUrl {
  readonly platform: Platform
  readonly channelSlug: string
}

export interface ChannelInputChangeResult {
  readonly platform?: Platform
  readonly value: string
}

const HTTP_SCHEME_PATTERN = /^https?:\/\//i
const ANY_SCHEME_PATTERN = /^[a-z][a-z0-9+.-]*:/i
const KICK_SLUG_PATTERN = /^[a-z0-9_-]{1,50}$/
const VKPLAY_SLUG_PATTERN = /^[a-z0-9_-]{1,50}$/
const YOUTUBE_CHANNEL_ID_PATTERN = /^UC[A-Za-z0-9_-]{22}$/
const YOUTUBE_HANDLE_PATTERN = /^[\p{L}\p{N}._-]{1,100}$/u

const TWITCH_CHANNEL_HOSTS = new Set(['twitch.tv', 'www.twitch.tv', 'm.twitch.tv', 'go.twitch.tv'])
const TWITCH_RESERVED_PATHS = new Set([
  'activate',
  'activity',
  'broadcast',
  'clip',
  'clips',
  'dashboard',
  'directory',
  'downloads',
  'drops',
  'embed',
  'following',
  'friends',
  'inventory',
  'jobs',
  'login',
  'logout',
  'manager',
  'messages',
  'moderator',
  'p',
  'payments',
  'popout',
  'prime',
  'products',
  'search',
  'settings',
  'signup',
  'store',
  'subs',
  'subscriptions',
  'team',
  'turbo',
  'u',
  'videos',
  'wallet',
])

const KICK_CHANNEL_HOSTS = new Set(['kick.com', 'www.kick.com', 'm.kick.com'])
const KICK_RESERVED_PATHS = new Set([
  'about',
  'api',
  'auth',
  'browse',
  'categories',
  'category',
  'clip',
  'clips',
  'community-guidelines',
  'dashboard',
  'dmca-policy',
  'following',
  'help',
  'login',
  'popout',
  'privacy-policy',
  'register',
  'search',
  'settings',
  'subscriptions',
  'terms-of-service',
  'transactions',
  'video',
  'videos',
])

const YOUTUBE_CHANNEL_HOSTS = new Set(['youtube.com', 'www.youtube.com', 'm.youtube.com'])
const YOUTUBE_STUDIO_HOST = 'studio.youtube.com'

const VKPLAY_CHANNEL_HOSTS = new Set([
  'live.vkvideo.ru',
  'www.live.vkvideo.ru',
  'm.live.vkvideo.ru',
  'live.vkplay.ru',
  'www.live.vkplay.ru',
  'm.live.vkplay.ru',
  'vkplay.live',
  'www.vkplay.live',
  'm.vkplay.live',
])
const VKPLAY_RESERVED_PATHS = new Set([
  'about',
  'app',
  'auth',
  'categories',
  'category',
  'directory',
  'docs',
  'embed',
  'following',
  'login',
  'logout',
  'oauth',
  'privacy',
  'profile',
  'rules',
  'search',
  'settings',
  'support',
  'terms',
])

function decodeSegment(segment: string | undefined): string | null {
  if (!segment) return null
  try {
    return decodeURIComponent(segment)
  } catch {
    return null
  }
}

function pathSegments(url: URL): string[] {
  return url.pathname.split('/').filter((segment) => segment.length > 0)
}

function parseUrlCandidate(input: string): URL | null {
  const trimmed = input.trim()
  if (!trimmed || /\s/.test(trimmed)) return null

  let candidate: string
  if (HTTP_SCHEME_PATTERN.test(trimmed)) {
    candidate = trimmed
  } else if (trimmed.startsWith('//')) {
    candidate = `https:${trimmed}`
  } else if (
    trimmed.includes('/') &&
    !trimmed.startsWith('/') &&
    !trimmed.startsWith('@') &&
    !ANY_SCHEME_PATTERN.test(trimmed)
  ) {
    candidate = `https://${trimmed}`
  } else {
    return null
  }

  const parsed = URL.parse(candidate)
  if (!parsed) return null
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null
  if (parsed.username || parsed.password) return null
  return parsed
}

function parseTwitchUrl(host: string, url: URL, segments: readonly string[]): string | null {
  if (host === 'player.twitch.tv') {
    const channel = url.searchParams.get('channel')?.trim().toLowerCase()
    return channel && TWITCH_LOGIN_PATTERN.test(channel) ? channel : null
  }

  if (host === 'dashboard.twitch.tv') {
    const first = decodeSegment(segments[0])?.toLowerCase()
    const channel = first === 'u' ? decodeSegment(segments[1])?.toLowerCase() : null
    return channel && TWITCH_LOGIN_PATTERN.test(channel) ? channel : null
  }

  if (!TWITCH_CHANNEL_HOSTS.has(host)) return null

  const first = decodeSegment(segments[0])?.toLowerCase()
  if (!first) return null

  let candidate: string | null = null
  if (first === 'popout') {
    const second = decodeSegment(segments[1])?.toLowerCase()
    candidate =
      second === 'moderator'
        ? (decodeSegment(segments[2])?.toLowerCase() ?? null)
        : (second ?? null)
  } else if (first === 'moderator' || first === 'embed' || first === 'subs' || first === 'u') {
    candidate = decodeSegment(segments[1])?.toLowerCase() ?? null
  } else if (!TWITCH_RESERVED_PATHS.has(first)) {
    candidate = first
  }

  return candidate && TWITCH_LOGIN_PATTERN.test(candidate) ? candidate : null
}

function parseKickUrl(host: string, segments: readonly string[]): string | null {
  if (host === 'player.kick.com') {
    const channel = decodeSegment(segments[0])?.toLowerCase()
    return channel && KICK_SLUG_PATTERN.test(channel) ? channel : null
  }

  if (!KICK_CHANNEL_HOSTS.has(host)) return null

  const first = decodeSegment(segments[0])?.toLowerCase()
  if (!first) return null

  let candidate: string | null = null
  if (first === 'popout') {
    candidate = decodeSegment(segments[1])?.toLowerCase() ?? null
  } else if (!KICK_RESERVED_PATHS.has(first)) {
    candidate = first
  }

  return candidate && KICK_SLUG_PATTERN.test(candidate) ? candidate : null
}

function parseYouTubeUrl(host: string, segments: readonly string[]): string | null {
  const isChannelHost = YOUTUBE_CHANNEL_HOSTS.has(host)
  if (!isChannelHost && host !== YOUTUBE_STUDIO_HOST) return null

  const first = decodeSegment(segments[0])
  if (!first) return null

  if (first.toLowerCase() === 'channel') {
    const channelId = decodeSegment(segments[1])
    return channelId && YOUTUBE_CHANNEL_ID_PATTERN.test(channelId) ? channelId : null
  }

  if (isChannelHost && first.startsWith('@')) {
    const handle = first.slice(1)
    return YOUTUBE_HANDLE_PATTERN.test(handle) ? `@${handle}` : null
  }

  return null
}

function parseVkPlayUrl(host: string, segments: readonly string[]): string | null {
  if (!VKPLAY_CHANNEL_HOSTS.has(host)) return null

  const first = decodeSegment(segments[0])?.toLowerCase()
  if (!first) return null

  let candidate: string | null = null
  if (first === 'app') {
    const second = decodeSegment(segments[1])?.toLowerCase()
    candidate = second === 'embed' ? (decodeSegment(segments[2])?.toLowerCase() ?? null) : null
  } else if (first === 'embed') {
    candidate = decodeSegment(segments[1])?.toLowerCase() ?? null
  } else if (!VKPLAY_RESERVED_PATHS.has(first)) {
    candidate = first
  }

  return candidate && VKPLAY_SLUG_PATTERN.test(candidate) ? candidate : null
}

export function parseChannelUrl(input: string): ParsedChannelUrl | null {
  const url = parseUrlCandidate(input)
  if (!url) return null

  const host = url.hostname.toLowerCase()
  const segments = pathSegments(url)

  const twitch = parseTwitchUrl(host, url, segments)
  if (twitch) return { platform: 'twitch', channelSlug: twitch }

  const kick = parseKickUrl(host, segments)
  if (kick) return { platform: 'kick', channelSlug: kick }

  const youtube = parseYouTubeUrl(host, segments)
  if (youtube) return { platform: 'youtube', channelSlug: youtube }

  const vkplay = parseVkPlayUrl(host, segments)
  if (vkplay) return { platform: 'vkplay', channelSlug: vkplay }

  return null
}

export function isSingleCharEdit(previous: string, next: string): boolean {
  const diff = next.length - previous.length
  if (diff !== 1 && diff !== -1) return false

  const shorter = diff > 0 ? previous : next
  const longer = diff > 0 ? next : previous

  let prefix = 0
  while (prefix < shorter.length && shorter.charCodeAt(prefix) === longer.charCodeAt(prefix)) {
    prefix++
  }

  let suffix = 0
  while (
    suffix < shorter.length - prefix &&
    shorter.charCodeAt(shorter.length - 1 - suffix) ===
      longer.charCodeAt(longer.length - 1 - suffix)
  ) {
    suffix++
  }

  return prefix + suffix === shorter.length
}

export function resolveChannelInputChange(
  previous: string,
  next: string,
): ChannelInputChangeResult {
  const parsed = parseChannelUrl(next)
  if (!parsed) return { value: next }
  if (isSingleCharEdit(previous, next)) {
    return { platform: parsed.platform, value: next }
  }
  return { platform: parsed.platform, value: parsed.channelSlug }
}
