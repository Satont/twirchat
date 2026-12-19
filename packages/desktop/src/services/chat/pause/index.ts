import type { ChatPauseController, ChatPauseControllerOptions, ChatPauseReason } from './types'

export function createPauseController<T = ReturnType<typeof setTimeout>>(
  options: ChatPauseControllerOptions<T>,
): ChatPauseController {
  const now = options.now ?? (() => performance.now())
  const schedule = (callback: () => void, ms: number): (() => void) => {
    if (options.schedule && options.cancel) {
      const handle = options.schedule(callback, ms)
      return () => options.cancel?.(handle)
    }
    const handle = setTimeout(callback, ms)
    return () => clearTimeout(handle)
  }
  const cancel = (handle: () => void) => handle()
  const deadlines = new Map<ChatPauseReason, number | null>()
  let timer: { handle: () => void; deadline: number } | null = null
  let generation = 0
  let paused = false
  let disposed = false

  function cancelTimer(): void {
    generation++
    if (timer !== null) cancel(timer.handle)
    timer = null
  }
  function expire(): void {
    const current = now()
    for (const [reason, deadline] of deadlines)
      if (deadline !== null && deadline <= current) deadlines.delete(reason)
  }
  function synchronize(): void {
    expire()
    let nearest = Infinity
    for (const deadline of deadlines.values())
      if (deadline !== null) nearest = Math.min(nearest, deadline)
    if (timer?.deadline !== nearest) {
      cancelTimer()
      if (nearest !== Infinity) {
        const scheduledGeneration = generation
        const handle = schedule(
          () => {
            if (disposed || scheduledGeneration !== generation) return
            timer = null
            synchronize()
          },
          Math.min(2_147_483_647, Math.max(0, nearest - now())),
        )
        timer = { handle, deadline: nearest }
      }
    }
    const next = deadlines.size > 0
    if (next !== paused) {
      paused = next
      options.onChange(next)
    }
  }
  function liveReasons(): ReadonlySet<ChatPauseReason> {
    const current = now()
    return new Set(
      [...deadlines]
        .filter(([, deadline]) => deadline === null || deadline > current)
        .map(([reason]) => reason),
    )
  }
  return {
    add(reason, durationMs) {
      if (disposed) return
      if (durationMs !== undefined && durationMs !== null) {
        if (!Number.isFinite(durationMs) || !Number.isFinite(now() + durationMs))
          throw new Error('Pause duration must be finite, or null for an indefinite pause.')
        if (durationMs <= 0) deadlines.delete(reason)
        else deadlines.set(reason, now() + durationMs)
      } else deadlines.set(reason, null)
      synchronize()
    },
    remove(reason) {
      if (disposed) return
      deadlines.delete(reason)
      synchronize()
    },
    clear() {
      if (disposed) return
      deadlines.clear()
      synchronize()
    },
    deactivate() {
      if (disposed) return
      deadlines.delete('keyboardModifier')
      deadlines.delete('doubleClick')
      synchronize()
    },
    isPaused: () => !disposed && liveReasons().size > 0,
    reasons: () => liveReasons(),
    dispose() {
      if (disposed) return
      disposed = true
      cancelTimer()
      deadlines.clear()
    },
  }
}

export {
  DEFAULT_CHAT_PAUSE_PREFERENCES,
  DOUBLE_CLICK_PAUSE_MS,
  PAUSE_MODIFIER_KEYS,
  SELECTION_ARM_PAUSE_MS,
} from './consts'
export type {
  ChatPauseController,
  ChatPauseControllerOptions,
  ChatPausePreferences,
  ChatPauseReason,
  PauseModifierKey,
} from './types'
export {
  hoverPauseDurationMs,
  matchesPauseModifier,
  normalizePauseModifier,
  validateChatPausePreferences,
} from './utils'
