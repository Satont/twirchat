import type { ChatPausePreferences, PauseModifierKey } from './types'

export const DOUBLE_CLICK_PAUSE_MS = 200
export const SELECTION_ARM_PAUSE_MS = 400
export const PAUSE_MODIFIER_KEYS: PauseModifierKey[] = ['ctrl', 'alt', 'shift', 'cmd']

export const DEFAULT_CHAT_PAUSE_PREFERENCES: Readonly<ChatPausePreferences> = {
  hoverSeconds: 0,
  modifier: 'none',
  doubleClickLinks: false,
}
