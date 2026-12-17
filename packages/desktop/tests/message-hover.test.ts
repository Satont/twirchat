import { describe, expect, test } from 'bun:test'

import { createMessageHoverTracker } from '../src/gpuix/message-hover'

describe('createMessageHoverTracker', () => {
  test('keeps hover active while pointer hands off from occluded row to action button', async () => {
    const states: boolean[] = []
    const tracker = createMessageHoverTracker((next) => states.push(next), 20)

    tracker.setSource('row', true)
    expect(states).toEqual([true])

    // Row leaves BEFORE copy button enters (occlusion + flushSync ordering).
    tracker.setSource('row', false)
    await Bun.sleep(5)
    tracker.setSource('copy', true)

    await Bun.sleep(30)
    expect(states).toEqual([true])

    // Moving from copy button to more button in reverse leave-then-enter order stays hovered.
    tracker.setSource('copy', false)
    await Bun.sleep(5)
    tracker.setSource('more', true)

    await Bun.sleep(30)
    expect(states).toEqual([true])

    // Leaving every source clears hover after the grace window.
    tracker.setSource('more', false)
    expect(states).toEqual([true])
    await Bun.sleep(30)
    expect(states).toEqual([true, false])
    tracker.dispose()
  })

  test('stays hovered while another source remains active without starting a timer', async () => {
    const states: boolean[] = []
    const tracker = createMessageHoverTracker((next) => states.push(next), 10)

    tracker.setSource('row', true)
    tracker.setSource('actions', true)
    tracker.setSource('row', false)
    await Bun.sleep(25)
    expect(states).toEqual([true])

    tracker.setSource('actions', false)
    await Bun.sleep(25)
    expect(states).toEqual([true, false])
    tracker.dispose()
  })

  test('reset immediately clears hover and cancels pending leave timer', async () => {
    const states: boolean[] = []
    const tracker = createMessageHoverTracker((next) => states.push(next), 30)

    tracker.setSource('row', true)
    tracker.setSource('row', false)
    tracker.reset()
    expect(states).toEqual([true, false])

    await Bun.sleep(45)
    expect(states).toEqual([true, false])
  })

  test('dispose cancels pending leave timer without emitting stale callback', async () => {
    const states: boolean[] = []
    const tracker = createMessageHoverTracker((next) => states.push(next), 20)

    tracker.setSource('row', true)
    tracker.setSource('row', false)
    tracker.dispose()

    await Bun.sleep(35)
    expect(states).toEqual([true])
  })
})
