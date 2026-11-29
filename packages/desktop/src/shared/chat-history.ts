import type { TwitchHistorySource } from '@twirchat/shared/twitch-history'
import type { NormalizedChatMessage, Platform } from '@twirchat/shared/types'

export interface UserChatHistoryCursor {
  createdAt: number
  id: string
  platform?: Platform
  channelId?: string
}

export interface ChatHistoryQuery {
  platform?: Platform
  channelId?: string
  author?: string
  authorId?: string
  text?: string
  since?: number
  until?: number
  limit?: number
  cursor?: UserChatHistoryCursor
}

export interface UserChatHistoryPage {
  messages: NormalizedChatMessage[]
  nextCursor: UserChatHistoryCursor | null
  hasMore: boolean
  history?: {
    sources: TwitchHistorySource[]
    partial: boolean
    truncated: boolean
    error?: string
  }
}

export interface ChatLoggingSettings {
  twitchHistoryEnabled: boolean
  enabled: boolean
  directory: string
  channels: { platform: Platform; channelId: string }[]
  timestamps: boolean
  rotation: 'daily' | 'session'
  maxFileBytes: number
  maxMessages: number
  maxAgeDays: number
}
