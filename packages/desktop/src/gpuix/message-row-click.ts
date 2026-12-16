import type { EventPayload } from '@gpuix/react'

/**
 * GPUIX delivers `click` as a bubbling mouse-up without propagation control:
 * a click on a link, name or button inside a chat row reaches the row too,
 * child first and in the same native dispatch. Interactive children claim
 * their release so the row's double-click reply leaves it alone.
 *
 * `click` also ignores where the press began. A row drag (the moderation rail)
 * that loses its pointer capture never sees its release, which then lands on
 * whatever child is under the pointer. Claiming that release ends the drag
 * instead of activating the child.
 */
interface ClickIdentity {
  readonly x: number | undefined
  readonly y: number | undefined
  readonly clickCount: number | undefined
}

interface PointerOrigin {
  readonly x: number
  readonly y: number
}

const SELECTION_DRAG_THRESHOLD_PX = 4

let claimed: ClickIdentity | null = null
let claimedContextMenu: Pick<ClickIdentity, 'x' | 'y'> | null = null
let armedDrag: (() => void) | null = null
let primaryPressOrigin: PointerOrigin | null = null

/** Arms a row drag until the returned disarm runs; a stray release cancels it. */
export function armMessageRowDrag(cancel: () => void): () => void {
  armedDrag = cancel
  return () => {
    if (armedDrag === cancel) armedDrag = null
  }
}

/** Records where a primary press started in chat so drag releases do not trigger links or cards. */
export function recordMessageRowMouseDown(event: EventPayload): void {
  if ((event.button ?? 0) !== 0 || event.isRightClick) return
  if (event.x === undefined || event.y === undefined) {
    primaryPressOrigin = null
    return
  }
  primaryPressOrigin = { x: event.x, y: event.y }
}

export function clearMessageRowMouseDown(): void {
  primaryPressOrigin = null
}

/**
 * True when a primary release ended a text-selection drag rather than a click.
 * Double-clicks (`clickCount >= 2`) are not suppressed so double-click-to-open-links still works.
 */
export function isMessageRowSelectionDrag(event: EventPayload, hasSelection: boolean): boolean {
  if ((event.clickCount ?? 1) !== 1) return false
  if (hasSelection) return true
  if (!primaryPressOrigin || event.x === undefined || event.y === undefined) return false
  return (
    Math.hypot(event.x - primaryPressOrigin.x, event.y - primaryPressOrigin.y) >
    SELECTION_DRAG_THRESHOLD_PX
  )
}

/**
 * Claims a release for an interactive child. False when the release belongs to
 * an armed row drag or a text-selection drag: the child must not activate.
 */
export function claimMessageRowClick(
  event: EventPayload,
  options?: { hasSelection?: boolean },
): boolean {
  claimed = { x: event.x, y: event.y, clickCount: event.clickCount }
  const cancelDrag = armedDrag
  if (cancelDrag) {
    armedDrag = null
    cancelDrag()
    primaryPressOrigin = null
    return false
  }
  if (
    options?.hasSelection !== undefined &&
    isMessageRowSelectionDrag(event, options.hasSelection)
  ) {
    primaryPressOrigin = null
    return false
  }
  primaryPressOrigin = null
  return true
}

/** True for an unclaimed primary double-click; consumes the matching claim either way. */
export function isMessageRowDoubleClick(event: EventPayload): boolean {
  const claim = claimed
  if (
    claim &&
    claim.x === event.x &&
    claim.y === event.y &&
    claim.clickCount === event.clickCount
  ) {
    claimed = null
    return false
  }
  return (event.button ?? 0) === 0 && event.isRightClick !== true && event.clickCount === 2
}

/** Claims a secondary press for an interactive child, so the row keeps its menu closed. */
export function claimMessageRowContextMenu(event: EventPayload): void {
  claimedContextMenu = { x: event.x, y: event.y }
}

/** True when no child claimed this secondary press; consumes the claim either way. */
export function isMessageRowContextMenu(event: EventPayload): boolean {
  const claim = claimedContextMenu
  claimedContextMenu = null
  return !claim || claim.x !== event.x || claim.y !== event.y
}
