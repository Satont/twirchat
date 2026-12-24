/**
 * Single shared delay timer for chat badge and emote tooltips.
 *
 * Mounting a full `@gpuix/react` Tooltip (2 timer refs, cleanup effect,
 * controllable state, context provider, cloned trigger handlers) on every badge
 * and emote in every chat row creates thousands of closures and fibers during
 * high-traffic chat. Keeping one shared timer lets closed triggers stay plain
 * elements with zero effects or refs until the pointer actually rests on one.
 */

let pendingTimer: ReturnType<typeof setTimeout> | null = null
let pendingOwner: (() => void) | null = null

export function scheduleHoverTooltip(delayMs: number, open: () => void): void {
  if (pendingTimer !== null) {
    clearTimeout(pendingTimer)
    pendingTimer = null
  }
  pendingOwner = open
  pendingTimer = setTimeout(() => {
    pendingTimer = null
    if (pendingOwner === open) {
      pendingOwner = null
      open()
    }
  }, delayMs)
}

export function cancelHoverTooltip(open: () => void): void {
  if (pendingOwner !== open) return
  if (pendingTimer !== null) {
    clearTimeout(pendingTimer)
    pendingTimer = null
  }
  pendingOwner = null
}
