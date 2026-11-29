import type { Platform } from '@twirchat/shared/types'

import type {
  ChatHistoryQuery,
  UserChatHistoryCursor,
  UserChatHistoryPage,
} from '../../shared/chat-history'
import {
  exportChatHistory,
  flushChatLogs,
  getChatHistory,
  getChatLoggingSettings,
  getChatLoggingStatus,
  saveChatLoggingSettings,
} from './chat-history'
import type { TwitchHistoryRuntime } from './twitch-history'

interface UserChatHistoryRequest {
  platform: Platform
  platformUserId: string
  channelId?: string
  username?: string
  limit?: number
  cursor?: UserChatHistoryCursor
}

export function createChatHistoryApi(
  history: Pick<TwitchHistoryRuntime, 'query' | 'export'> | undefined,
) {
  return {
    getChatHistory: (query: ChatHistoryQuery) => history?.query(query) ?? getChatHistory(query),
    getChatLoggingSettings,
    saveChatLoggingSettings,
    exportChatHistory: (
      params: Parameters<TwitchHistoryRuntime['export']>[0],
    ): Promise<{
      path: string
      count: number
      history?: UserChatHistoryPage['history']
    }> => history?.export(params) ?? exportChatHistory(params),
    getChatLoggingStatus,
    flushChatLogs,
    async getUserChatHistory({
      platform,
      platformUserId,
      channelId,
      username,
      limit,
      cursor,
    }: UserChatHistoryRequest): Promise<UserChatHistoryPage> {
      const query = { platform, channelId, authorId: platformUserId, limit: limit ?? 50, cursor }
      return history?.query(query, username) ?? getChatHistory(query)
    },
  }
}

export type ChatHistoryApi = ReturnType<typeof createChatHistoryApi>
