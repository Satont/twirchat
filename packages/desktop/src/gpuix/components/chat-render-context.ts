import type { EmoteCatalogEntry } from '@twirchat/shared/protocol'
import type { Platform } from '@twirchat/shared/types'
import { createContext } from 'react'

import type { EmotePreferences } from '../../services/provider-emotes'

/**
 * Pane-wide read-only render data hoisted out of individual `ChatMessage` rows
 * so 30-200 mounted rows do not each maintain duplicate store subscriptions.
 */
export interface ChatPaneRenderContextValue {
  readonly doubleClickLinks: boolean
  readonly emotePreferences: EmotePreferences
  readonly emoteCatalogs: ReadonlyMap<string, EmoteCatalogEntry[]>
  readonly ownUserIdByPlatform: ReadonlyMap<Platform, string>
}

export const ChatPaneRenderContext = createContext<ChatPaneRenderContextValue | null>(null)
