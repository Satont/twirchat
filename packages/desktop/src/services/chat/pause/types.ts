export type ChatPauseReason =
  | 'mouse'
  | 'keyboardModifier'
  | 'doubleClick'
  | 'selection'
  | 'manual'
  | 'search'

export type PauseModifierKey = 'ctrl' | 'alt' | 'shift' | 'cmd'

export interface ChatPausePreferences {
  hoverSeconds: number
  modifier: string
  doubleClickLinks: boolean
}

export interface ChatPauseController {
  add(reason: ChatPauseReason, durationMs?: number | null): void
  remove(reason: ChatPauseReason): void
  clear(): void
  deactivate(): void
  isPaused(): boolean
  reasons(): ReadonlySet<ChatPauseReason>
  dispose(): void
}

export interface ChatPauseControllerOptions<T = ReturnType<typeof setTimeout>> {
  onChange(paused: boolean): void
  now?: () => number
  schedule?: (callback: () => void, durationMs: number) => T
  cancel?: (handle: T) => void
}
