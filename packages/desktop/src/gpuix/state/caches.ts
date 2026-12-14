import type { NormalizedChatMessage } from '@twirchat/shared/types'

import { runInBackground } from '../../services/background-task'
import { createStore, type Store } from '../../state/create-store'
import { persistentResource } from '../../state/persistent-resources'

type AvatarPlatform = 'twitch' | 'kick'

type AvatarLookup = (params: {
  platform: AvatarPlatform
  authorId: string
  username?: string
}) => Promise<{ avatarUrl?: string }>

export const avatarRevisionStore = persistentResource('avatarRevision', () =>
  createStore<number>(0),
)

const avatarUrls = new Map<string, string>()
const avatarRequested = new Set<string>()
let avatarLookup: AvatarLookup | null = null
const MAX_AVATAR_URLS = 2000
const MAX_AVATAR_REQUESTED = 4000

function capAvatarCaches(): void {
  while (avatarUrls.size > MAX_AVATAR_URLS) {
    const oldest = avatarUrls.keys().next().value
    if (oldest === undefined) break
    avatarUrls.delete(oldest)
  }
  while (avatarRequested.size > MAX_AVATAR_REQUESTED) {
    const oldest = avatarRequested.keys().next().value
    if (oldest === undefined) break
    avatarRequested.delete(oldest)
  }
}

export function initAvatarCache(lookup: AvatarLookup): void {
  avatarLookup = lookup
}

// ── Avatars ─────────────────────────────────────────────────────────────────

function avatarPlatform(message: NormalizedChatMessage): AvatarPlatform | undefined {
  if (message.author.id.trim() === '') return undefined
  if (message.platform === 'twitch') return 'twitch'
  if (
    message.platform === 'kick' &&
    ((message.author.username ?? '').trim() !== '' || message.author.avatarUrl)
  ) {
    return 'kick'
  }
  return undefined
}

function normalizedUrl(value: string | undefined): string | undefined {
  const normalized = value?.trim()
  return normalized || undefined
}

export function avatarUrlForUser(platform: AvatarPlatform, userId: string): string | undefined {
  return avatarUrls.get(`${platform}:${userId}`)
}

export function ensureAvatarForUser(
  platform: AvatarPlatform,
  userId: string,
  username?: string,
): void {
  const key = `${platform}:${userId}`
  if (!avatarLookup || avatarUrls.has(key) || avatarRequested.has(key)) return
  avatarRequested.add(key)
  capAvatarCaches()
  runInBackground(
    avatarLookup({ platform, authorId: userId, ...(username ? { username } : {}) })
      .then((resolution) => {
        const url = normalizedUrl(resolution.avatarUrl)
        if (url) {
          avatarUrls.set(key, url)
          capAvatarCaches()
          avatarRevisionStore.modify((value) => value + 1)
        }
      })
      .catch(() => undefined),
    'caches background operation failed',
  )
}

export function avatarUrlFor(message: NormalizedChatMessage): string | undefined {
  const supplied = normalizedUrl(message.author.avatarUrl)
  if (supplied) return supplied
  const platform = avatarPlatform(message)
  if (!platform) return undefined
  return avatarUrls.get(`${platform}:${message.author.id}`)
}

export function ensureAvatar(message: NormalizedChatMessage): void {
  const platform = avatarPlatform(message)
  if (!platform || !avatarLookup) return
  const key = `${platform}:${message.author.id}`

  const supplied = normalizedUrl(message.author.avatarUrl)
  if (supplied) {
    if (!avatarUrls.has(key)) {
      avatarUrls.set(key, supplied)
      capAvatarCaches()
      avatarRevisionStore.modify((v) => v + 1)
    }
    return
  }
  if (avatarUrls.has(key) || avatarRequested.has(key)) return

  avatarRequested.add(key)
  capAvatarCaches()
  runInBackground(
    avatarLookup({
      platform,
      authorId: message.author.id,
      ...(message.author.username ? { username: message.author.username } : {}),
    })
      .then((resolution) => {
        const url = normalizedUrl(resolution.avatarUrl)
        if (url) {
          avatarUrls.set(key, url)
          capAvatarCaches()
          avatarRevisionStore.modify((v) => v + 1)
        }
      })
      .catch(() => undefined),
    'caches background operation failed',
  )
}

declare module '../../state/persistent-resources' {
  interface PersistentResources {
    avatarRevision: Store<number>
  }
}
