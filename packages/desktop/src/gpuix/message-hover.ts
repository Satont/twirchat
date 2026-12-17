export type MessageHoverSource = 'row' | 'actions' | 'reply' | 'copy' | 'more'

const SOURCE_BITS: Readonly<Record<MessageHoverSource, number>> = {
  row: 1 << 0,
  actions: 1 << 1,
  reply: 1 << 2,
  copy: 1 << 3,
  more: 1 << 4,
}

/**
 * Grace window before unmounting hover actions after all sources report leave.
 *
 * In GPUI, absolutely positioned overlays and opaque buttons use
 * `BlockMouseExceptScroll`, which causes the parent row's hitbox to report
 * `onMouseLeave` whenever the pointer moves onto the action toolbar or when
 * the toolbar mounts underneath a stationary pointer. Holding hover open for
 * two frames lets the entering child's `onMouseEnter` cancel the leave so the
 * toolbar never unmounts mid-hover or mid-click.
 */
export const MESSAGE_HOVER_LEAVE_GRACE_MS = 32

export interface MessageHoverTracker {
  setSource: (source: MessageHoverSource, active: boolean) => void
  reset: () => void
  dispose: () => void
}

export function createMessageHoverTracker(
  onHoveredChange: (hovered: boolean) => void,
  graceMs = MESSAGE_HOVER_LEAVE_GRACE_MS,
): MessageHoverTracker {
  let mask = 0
  let hovered = false
  let leaveTimer: ReturnType<typeof setTimeout> | null = null

  const clearLeaveTimer = () => {
    if (leaveTimer !== null) {
      clearTimeout(leaveTimer)
      leaveTimer = null
    }
  }

  const commitHovered = (next: boolean) => {
    if (hovered === next) return
    hovered = next
    onHoveredChange(next)
  }

  return {
    setSource(source, active) {
      const bit = SOURCE_BITS[source]
      if (active) {
        mask |= bit
        clearLeaveTimer()
        commitHovered(true)
        return
      }
      mask &= ~bit
      if (mask !== 0 || !hovered) return
      clearLeaveTimer()
      leaveTimer = setTimeout(() => {
        leaveTimer = null
        if (mask === 0) commitHovered(false)
      }, graceMs)
    },
    reset() {
      mask = 0
      clearLeaveTimer()
      commitHovered(false)
    },
    dispose() {
      mask = 0
      clearLeaveTimer()
    },
  }
}
