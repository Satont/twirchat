/**
 * Coordinates the single open message actions menu per window scope.
 * Opening a menu closes any previously open one, and scrolling a message list
 * closes the active menu without notifying unrelated rows.
 */

import type { EventPayload } from '@gpuix/react'
import { useEffect, useRef } from 'react'

import { useWindowScope } from './window-scope'

type CloseMessageMenu = () => void

interface ScrollIdentity {
  readonly x: number | undefined
  readonly y: number | undefined
  readonly deltaX: number | undefined
  readonly deltaY: number | undefined
}

const activeMenus = new Map<string, CloseMessageMenu>()
let claimedMenuScroll: ScrollIdentity | null = null

/** Claim a scroll event originating inside an open message menu so outer lists do not close it. */
export function claimMessageMenuScroll(event: EventPayload): void {
  const claim: ScrollIdentity = {
    x: event.x,
    y: event.y,
    deltaX: event.deltaX,
    deltaY: event.deltaY,
  }
  claimedMenuScroll = claim
  queueMicrotask(() => {
    if (claimedMenuScroll === claim) claimedMenuScroll = null
  })
}

/** True when the scroll event was claimed by an open message menu; consumes a matching claim. */
export function isMessageMenuScrollClaimed(event: EventPayload): boolean {
  const claim = claimedMenuScroll
  if (
    claim &&
    claim.x === event.x &&
    claim.y === event.y &&
    claim.deltaX === event.deltaX &&
    claim.deltaY === event.deltaY
  ) {
    claimedMenuScroll = null
    return true
  }
  return false
}

/**
 * Close the open message menu in `scope` when an outer message list scrolls.
 * Returns true if the event was claimed by the menu itself (and therefore ignored).
 */
export function handleMessageListScroll(event: EventPayload, scope = 'main'): boolean {
  if (isMessageMenuScrollClaimed(event)) return true
  if ((event.deltaY ?? 0) !== 0 || (event.deltaX ?? 0) !== 0) closeOpenMessageMenu(scope)
  return false
}

/** Register `close` as the sole open message menu in `scope`, closing any previous one. */
export function registerOpenMessageMenu(close: CloseMessageMenu, scope = 'main'): () => void {
  const previous = activeMenus.get(scope)
  if (previous && previous !== close) {
    activeMenus.delete(scope)
    previous()
  }
  activeMenus.set(scope, close)
  return () => {
    if (activeMenus.get(scope) === close) activeMenus.delete(scope)
  }
}

/** Close the currently open message menu in `scope`, if any. */
export function closeOpenMessageMenu(scope = 'main'): boolean {
  const close = activeMenus.get(scope)
  if (!close) return false
  activeMenus.delete(scope)
  close()
  return true
}

/** Whether `scope` currently has an active message menu registered. */
export function hasOpenMessageMenu(scope = 'main'): boolean {
  return activeMenus.has(scope)
}

/** Register `close` as the sole active message menu while `open` is true. */
export function useActiveMessageMenu(open: boolean, close: CloseMessageMenu): void {
  const scope = useWindowScope()
  const closeRef = useRef(close)
  useEffect(() => {
    closeRef.current = close
  }, [close])
  useEffect(() => {
    if (!open) return undefined
    return registerOpenMessageMenu(() => closeRef.current(), scope)
  }, [open, scope])
}
