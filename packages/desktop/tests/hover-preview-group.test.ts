import { expect, test } from 'bun:test'

import { createHoverPreviewGroup } from '../src/gpuix/state/hover-preview-group'

test('claiming a preview closes the previously active preview', () => {
  const group = createHoverPreviewGroup()
  let first = 0
  let second = 0
  let third = 0
  group.register('first', () => first++)
  group.register('second', () => second++)
  group.register('third', () => third++)

  group.claim('first')
  expect({ first, second, third }).toEqual({ first: 0, second: 0, third: 0 })

  group.claim('second')
  expect({ first, second, third }).toEqual({ first: 1, second: 0, third: 0 })

  group.claim('second')
  expect({ first, second, third }).toEqual({ first: 1, second: 0, third: 0 })

  group.claim('third')
  expect({ first, second, third }).toEqual({ first: 1, second: 1, third: 0 })
})

test('a stale release cannot release the current preview', () => {
  const group = createHoverPreviewGroup()
  let closed = 0
  group.register('first', () => closed++)
  group.register('second', () => closed++)

  group.claim('first')
  group.claim('second')
  expect(closed).toBe(1)
  group.release('first')
  group.claim('first')
  expect(closed).toBe(2)
})

test('unregistering the active preview clears it', () => {
  const group = createHoverPreviewGroup()
  let first = 0
  let second = 0
  const unregisterFirst = group.register('first', () => first++)
  group.register('second', () => second++)

  group.claim('first')
  unregisterFirst()
  group.claim('second')
  expect({ first, second }).toEqual({ first: 0, second: 0 })
})

test('unregistered previews no longer receive closes', () => {
  const group = createHoverPreviewGroup()
  let first = 0
  let second = 0
  group.register('first', () => first++)
  const unregisterSecond = group.register('second', () => second++)

  group.claim('first')
  group.claim('second')
  expect({ first, second }).toEqual({ first: 1, second: 0 })
  unregisterSecond()
  group.claim('first')
  expect({ first, second }).toEqual({ first: 1, second: 0 })
})
