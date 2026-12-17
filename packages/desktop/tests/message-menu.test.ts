import { describe, expect, test } from 'bun:test'

import {
  claimMessageMenuScroll,
  closeOpenMessageMenu,
  handleMessageListScroll,
  hasOpenMessageMenu,
  registerOpenMessageMenu,
} from '../src/gpuix/state/message-menu'

describe('message-menu coordinator', () => {
  test('opening a second menu closes the first menu in the same scope', () => {
    const scope = 'test-single'
    let firstClosed = 0
    let secondClosed = 0

    const unregisterFirst = registerOpenMessageMenu(() => {
      firstClosed += 1
    }, scope)
    expect(hasOpenMessageMenu(scope)).toBe(true)

    const unregisterSecond = registerOpenMessageMenu(() => {
      secondClosed += 1
    }, scope)
    expect(firstClosed).toBe(1)
    expect(secondClosed).toBe(0)
    expect(hasOpenMessageMenu(scope)).toBe(true)

    // Stale cleanup from the replaced menu must not clear the active second menu.
    unregisterFirst()
    expect(hasOpenMessageMenu(scope)).toBe(true)

    expect(closeOpenMessageMenu(scope)).toBe(true)
    expect(secondClosed).toBe(1)
    expect(hasOpenMessageMenu(scope)).toBe(false)

    unregisterSecond()
    expect(closeOpenMessageMenu(scope)).toBe(false)
  })

  test('scopes are isolated per window', () => {
    const scopeA = 'test-scope-a'
    const scopeB = 'test-scope-b'
    let closedA = 0
    let closedB = 0

    const unregisterA = registerOpenMessageMenu(() => {
      closedA += 1
    }, scopeA)
    const unregisterB = registerOpenMessageMenu(() => {
      closedB += 1
    }, scopeB)

    expect(closeOpenMessageMenu(scopeA)).toBe(true)
    expect(closedA).toBe(1)
    expect(closedB).toBe(0)
    expect(hasOpenMessageMenu(scopeA)).toBe(false)
    expect(hasOpenMessageMenu(scopeB)).toBe(true)

    unregisterA()
    unregisterB()
    expect(hasOpenMessageMenu(scopeB)).toBe(false)
  })

  test('ignores scroll events claimed by the open menu and closes on outer list scroll', async () => {
    const scope = 'test-scroll-claim'
    let closed = 0
    const unregister = registerOpenMessageMenu(() => {
      closed += 1
    }, scope)

    const menuScroll = {
      elementId: 1,
      eventType: 'scroll',
      x: 240,
      y: 310,
      deltaX: 0,
      deltaY: -120,
    }
    claimMessageMenuScroll(menuScroll)
    expect(handleMessageListScroll(menuScroll, scope)).toBe(true)
    expect(closed).toBe(0)
    expect(hasOpenMessageMenu(scope)).toBe(true)

    // A claimed scroll that never bubbles is cleared after the microtask.
    claimMessageMenuScroll(menuScroll)
    await Promise.resolve()
    expect(handleMessageListScroll(menuScroll, scope)).toBe(false)
    expect(closed).toBe(1)
    expect(hasOpenMessageMenu(scope)).toBe(false)

    unregister()
  })
})
