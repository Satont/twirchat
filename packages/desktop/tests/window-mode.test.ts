import { expect, test } from 'bun:test'

import { createRendererState, type NativeRenderer } from '@gpuix/native/host'

import {
  observeWindowMode,
  readWindowMode,
  type WindowBoundsMode,
} from '../src/services/window-mode'
import type { NativeWindowBounds } from '../src/services/window-session'

type ModeRenderer = NativeRenderer & {
  getWindowBounds(): NativeWindowBounds | null
}

function fixture(initial: WindowBoundsMode = 'windowed') {
  let bounds: NativeWindowBounds | null = {
    x: 0,
    y: 0,
    width: 1200,
    height: 800,
    mode: initial,
  }
  const renderer: ModeRenderer = {
    applyBatch: () => [],
    getWindowBounds: () => bounds,
  }
  const state = createRendererState(renderer)
  const root = state.attach()
  return {
    renderer,
    state,
    root,
    setMode(mode: WindowBoundsMode) {
      bounds = bounds ? { ...bounds, mode } : null
    },
    clearBounds() {
      bounds = null
    },
  }
}

test('observes native windowBoundsChange mode transitions without duplicate notifications', () => {
  const f = fixture('windowed')
  expect(readWindowMode(f.renderer)).toBe('windowed')
  const seen: WindowBoundsMode[] = []
  const stop = observeWindowMode(f.renderer, (mode) => seen.push(mode))
  expect(seen).toEqual(['windowed'])

  f.state.dispatch({ elementId: 0, eventType: 'windowBoundsChange' })
  expect(seen).toEqual(['windowed'])

  f.setMode('maximized')
  expect(f.state.dispatch({ elementId: 0, eventType: 'windowBoundsChange' })).toBe(true)
  expect(seen).toEqual(['windowed', 'maximized'])

  f.setMode('fullscreen')
  f.state.dispatch({ elementId: 0, eventType: 'windowBoundsChange' })
  expect(seen).toEqual(['windowed', 'maximized', 'fullscreen'])

  stop()
  expect(f.state.dispatch({ elementId: 0, eventType: 'windowBoundsChange' })).toBe(false)
  expect(f.root.eventHandlers.size).toBe(0)
  f.root.detach()
})

test('falls back to windowed when bounds are unavailable or missing', () => {
  const f = fixture('maximized')
  f.clearBounds()
  expect(readWindowMode(f.renderer)).toBe('windowed')
  expect(readWindowMode({ applyBatch: () => [] })).toBe('windowed')
  f.root.detach()
})
