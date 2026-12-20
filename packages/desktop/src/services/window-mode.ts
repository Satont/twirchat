import {
  createRendererState,
  registerEventHandler,
  unregisterEventHandler,
  type NativeRenderer,
} from '@gpuix/native/host'
import { z } from 'zod'

import type { NativeWindowBounds } from './window-session'

export type WindowBoundsMode = NativeWindowBounds['mode']

const windowModeSchema = z.enum(['windowed', 'maximized', 'fullscreen'])
const WINDOW_MODE_ELEMENT = 0
const WINDOW_MODE_EVENT = 'windowBoundsChange'

function parseWindowMode(value: unknown): WindowBoundsMode {
  if (typeof value !== 'object' || value === null || !('mode' in value)) return 'windowed'
  const parsed = windowModeSchema.safeParse(value.mode)
  return parsed.success ? parsed.data : 'windowed'
}

/** Reads the cached native window mode without waiting for layout or the UI thread. */
export function readWindowMode(renderer: NativeRenderer): WindowBoundsMode {
  const getter: unknown = Reflect.get(renderer, 'getWindowBounds')
  if (typeof getter !== 'function') return 'windowed'
  return parseWindowMode(Reflect.apply(getter, renderer, []))
}

export function observeWindowMode(
  renderer: NativeRenderer,
  listener: (mode: WindowBoundsMode) => void,
): () => void {
  const root = createRendererState(renderer).current()
  if (!root) throw new Error('Window mode observation requires a mounted GPUIX root.')
  let active = true
  let current = readWindowMode(renderer)
  listener(current)
  const changed = () => {
    if (!active) return
    const next = readWindowMode(renderer)
    if (next === current) return
    current = next
    listener(next)
  }
  registerEventHandler(root.eventHandlers, WINDOW_MODE_ELEMENT, WINDOW_MODE_EVENT, changed)
  changed()
  return () => {
    active = false
    if (root.eventHandlers.get(WINDOW_MODE_ELEMENT)?.get(WINDOW_MODE_EVENT) === changed)
      unregisterEventHandler(root.eventHandlers, WINDOW_MODE_ELEMENT, WINDOW_MODE_EVENT)
  }
}
