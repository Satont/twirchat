import { afterEach, expect, test } from 'bun:test'

import {
  claimWindowSelectionOwner,
  clearActiveWindowSelection,
  getWindowSelection,
  registerWindowSelectionClearer,
  removeWindowSelectionState,
  updateWindowSelection,
} from '../src/gpuix/state/selection'

const SCOPE = 'selection-test-window'

afterEach(() => {
  removeWindowSelectionState(SCOPE)
})

test('tracks selection text and owning pane independently per window', () => {
  claimWindowSelectionOwner(SCOPE, 'pane-a')
  updateWindowSelection(SCOPE, 'hello Kappa')
  expect(getWindowSelection(SCOPE)).toEqual({ text: 'hello Kappa', ownerPaneKey: 'pane-a' })

  // Switching drag ownership transfers pause ownership to the new pane.
  claimWindowSelectionOwner(SCOPE, 'pane-b')
  expect(getWindowSelection(SCOPE)).toEqual({ text: 'hello Kappa', ownerPaneKey: 'pane-b' })

  // Clearing text drops the owner too.
  updateWindowSelection(SCOPE, null)
  expect(getWindowSelection(SCOPE)).toEqual({ text: null, ownerPaneKey: null })
})

test('clearActiveWindowSelection invokes the registered native clearer only when text is selected', () => {
  let cleared = 0
  const unregister = registerWindowSelectionClearer(SCOPE, () => {
    cleared += 1
  })
  expect(clearActiveWindowSelection(SCOPE)).toBe(false)
  expect(cleared).toBe(0)

  claimWindowSelectionOwner(SCOPE, 'pane-a')
  updateWindowSelection(SCOPE, 'selected line')
  expect(clearActiveWindowSelection(SCOPE)).toBe(true)
  expect(cleared).toBe(1)
  expect(getWindowSelection(SCOPE)).toEqual({ text: null, ownerPaneKey: null })
  unregister()
})
