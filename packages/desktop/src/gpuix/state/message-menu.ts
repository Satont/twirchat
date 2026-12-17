/**
 * Coordinates the single open message actions menu per window scope.
 * Opening a menu closes any previously open one, and scrolling a message list
 * closes the active menu without notifying unrelated rows.
 */

import { useEffect, useRef } from 'react'

import { useWindowScope } from './window-scope'

type CloseMessageMenu = () => void

const activeMenus = new Map<string, CloseMessageMenu>()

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
