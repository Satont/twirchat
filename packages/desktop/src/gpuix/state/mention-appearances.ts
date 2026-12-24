import type { NormalizedChatMessage, Platform } from '@twirchat/shared/types'

import { persistentResource } from '../../state/persistent-resources'

type Appearance = Readonly<Pick<NormalizedChatMessage['author'], 'id' | 'username' | 'color'>>

interface Entry {
  appearance: Appearance
  timestamp: number
}

function normalizeName(name: string): string {
  return (name.startsWith('@') ? name.slice(1) : name).toLowerCase()
}

export function mentionAppearanceKey(platform: Platform, name: string): string {
  return `${platform}:${normalizeName(name)}`
}

export function createMentionAppearances(capacity = 2000) {
  const entries = new Map<string, Entry>()
  const listenersByKey = new Map<string, Set<() => void>>()
  let pendingKeys: Set<string> | null = null

  function flushNotifications(): void {
    const keys = pendingKeys
    pendingKeys = null
    if (!keys) return
    for (const key of keys) {
      const listeners = listenersByKey.get(key)
      if (!listeners) continue
      for (const listener of [...listeners]) listener()
    }
  }

  function notify(key: string): void {
    if (!listenersByKey.has(key)) return
    if (!pendingKeys) {
      pendingKeys = new Set()
      queueMicrotask(flushNotifications)
    }
    pendingKeys.add(key)
  }

  function remember(key: string, author: NormalizedChatMessage['author'], timestamp: number) {
    const existing = entries.get(key)
    if (existing) {
      if (existing.timestamp > timestamp) return
      existing.timestamp = timestamp
      const { id, username, color } = existing.appearance
      if (author.id === id && author.username === username && author.color === color) return
    } else if (entries.size >= capacity) {
      // Trim in one pass so successive insertions don't each traverse deleted keys.
      const retain = Math.floor(capacity / 2)
      for (const oldest of entries.keys()) {
        if (entries.size <= retain) break
        entries.delete(oldest)
        notify(oldest)
      }
    }
    const { id, username, color } = author
    const appearance = { id, username, color }
    entries.set(key, { appearance, timestamp })
    notify(key)
  }

  return {
    addMessage({ platform, author, timestamp, type }: NormalizedChatMessage): void {
      if (type === 'system' || !author.id) return
      const username = author.username ? normalizeName(author.username) : ''
      const displayName = normalizeName(author.displayName)
      const time = timestamp.getTime()
      if (username) remember(`${platform}:${username}`, author, time)
      if (displayName && displayName !== username)
        remember(`${platform}:${displayName}`, author, time)
    },
    snapshot(key: string): Appearance | undefined {
      return entries.get(key)?.appearance
    },
    subscribe(key: string, listener: () => void): () => void {
      let listeners = listenersByKey.get(key)
      if (!listeners) {
        listeners = new Set()
        listenersByKey.set(key, listeners)
      }
      listeners.add(listener)
      return () => {
        const current = listenersByKey.get(key)
        if (!current) return
        current.delete(listener)
        if (current.size === 0) listenersByKey.delete(key)
      }
    },
  }
}

export const mentionAppearances = persistentResource('mentionAppearances', createMentionAppearances)

declare module '../../state/persistent-resources' {
  interface PersistentResources {
    mentionAppearances: ReturnType<typeof createMentionAppearances>
  }
}
