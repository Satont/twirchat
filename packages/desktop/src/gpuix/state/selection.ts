import { createStore, type Store } from '../../state/create-store'
import { persistentResource } from '../../state/persistent-resources'

export interface WindowSelectionState {
  readonly text: string | null
  readonly ownerPaneKey: string | null
}

const EMPTY_SELECTION: WindowSelectionState = { text: null, ownerPaneKey: null }

export const windowSelectionStore = persistentResource('ui:windowSelection', () =>
  createStore<ReadonlyMap<string, WindowSelectionState>>(new Map()),
)

const clearHandlers = new Map<string, () => void>()

export function registerWindowSelectionClearer(scope: string, clear: () => void): () => void {
  clearHandlers.set(scope, clear)
  return () => {
    if (clearHandlers.get(scope) === clear) clearHandlers.delete(scope)
  }
}

export function getWindowSelection(scope: string): WindowSelectionState {
  return windowSelectionStore.get().get(scope) ?? EMPTY_SELECTION
}

export function claimWindowSelectionOwner(scope: string, paneKey: string): void {
  windowSelectionStore.modify((current) => {
    const existing = current.get(scope)
    if (existing?.ownerPaneKey === paneKey) return current
    const next = new Map(current)
    next.set(scope, { text: existing?.text ?? null, ownerPaneKey: paneKey })
    return next
  })
}

export function updateWindowSelection(scope: string, text: string | null): void {
  const normalized = text && text.length > 0 ? text : null
  windowSelectionStore.modify((current) => {
    const existing = current.get(scope)
    const nextOwner = normalized ? (existing?.ownerPaneKey ?? null) : null
    if ((existing?.text ?? null) === normalized && (existing?.ownerPaneKey ?? null) === nextOwner) {
      return current
    }
    const next = new Map(current)
    if (normalized === null && nextOwner === null) next.delete(scope)
    else next.set(scope, { text: normalized, ownerPaneKey: nextOwner })
    return next
  })
}

export function clearActiveWindowSelection(scope: string): boolean {
  const existing = windowSelectionStore.get().get(scope)
  if (!existing?.text) return false
  clearHandlers.get(scope)?.()
  updateWindowSelection(scope, null)
  return true
}

export function removeWindowSelectionState(scope: string): void {
  clearHandlers.delete(scope)
  windowSelectionStore.modify((current) => {
    if (!current.has(scope)) return current
    const next = new Map(current)
    next.delete(scope)
    return next
  })
}

declare module '../../state/persistent-resources' {
  interface PersistentResources {
    'ui:windowSelection': Store<ReadonlyMap<string, WindowSelectionState>>
  }
}
