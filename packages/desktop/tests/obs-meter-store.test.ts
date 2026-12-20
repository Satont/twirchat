import { expect, test } from 'bun:test'

import {
  createObsMeterStore,
  IDLE_METER_READING,
  levelToMeterRatio,
  METER_ATTACK_TRANSITION,
  METER_RELEASE_TRANSITION,
  meterRatioToWidth,
  meterTransitionForDirection,
} from '../src/gpuix/components/obs-remote/meter-store'
import type { ObsAudioInput } from '../src/services/obs-remote'

function audioInput(overrides: Partial<ObsAudioInput> & { name: string }): ObsAudioInput {
  return {
    muted: false,
    volumeDb: 0,
    monitoring: 'OBS_MONITORING_TYPE_NONE',
    active: true,
    global: false,
    ...overrides,
  }
}

test('levelToMeterRatio maps linear levels onto the -60..0 dBFS range safely', () => {
  expect(levelToMeterRatio(0)).toBe(0)
  expect(levelToMeterRatio(-1)).toBe(0)
  expect(levelToMeterRatio(Number.NaN)).toBe(0)
  expect(levelToMeterRatio(Number.POSITIVE_INFINITY)).toBe(0)
  expect(levelToMeterRatio(0.001)).toBe(0)
  expect(levelToMeterRatio(0.1)).toBeCloseTo(40 / 60, 3)
  expect(levelToMeterRatio(1)).toBe(1)
  expect(levelToMeterRatio(2.5)).toBe(1)
})

test('meterRatioToWidth clamps and snaps to quarter-pixel steps', () => {
  expect(meterRatioToWidth(0, 250)).toBe(0)
  expect(meterRatioToWidth(-0.5, 250)).toBe(0)
  expect(meterRatioToWidth(Number.NaN, 250)).toBe(0)
  expect(meterRatioToWidth(0.5, 250)).toBe(125)
  expect(meterRatioToWidth(1.5, 250)).toBe(250)
  expect(meterRatioToWidth(0.5, 0)).toBe(0)
})

test('meterTransitionForDirection uses fast attack and ballistic release', () => {
  expect(meterTransitionForDirection('attack')).toBe(METER_ATTACK_TRANSITION)
  expect(meterTransitionForDirection('release')).toBe(METER_RELEASE_TRANSITION)
  expect(METER_ATTACK_TRANSITION.duration).toBeLessThan(METER_RELEASE_TRANSITION.duration)
})

test('tracks attack/release per channel, preserves unchanged references, and computes mix', () => {
  const meters = createObsMeterStore()
  const mic = audioInput({ name: 'Mic' })
  const ndi = audioInput({ name: 'NDI' })
  const monitorOnly = audioInput({
    name: 'Monitor',
    monitoring: 'OBS_MONITORING_TYPE_MONITOR_ONLY',
  })
  const inactive = audioInput({ name: 'Inactive', active: false })
  meters.setInputs([mic, ndi, monitorOnly, inactive])

  // Rising levels select attack.
  meters.setLevels(
    new Map([
      ['NDI', [0.2, 0.4]],
      ['Monitor', [0.8, 0.8]],
      ['Inactive', [0.8, 0.8]],
    ]),
  )
  const first = meters.store.get()
  expect(first.channels.get('Mic')).toBeUndefined()
  expect(first.channels.get('NDI')).toEqual({
    ratios: [levelToMeterRatio(0.2), levelToMeterRatio(0.4)],
    directions: ['attack', 'attack'],
  })
  // Estimated mix excludes monitor-only and inactive inputs.
  expect(first.mix).toEqual({
    ratios: [levelToMeterRatio(0.2), levelToMeterRatio(0.4)],
    directions: ['attack', 'attack'],
  })

  // Unchanged levels keep the exact store snapshot reference.
  meters.setLevels(
    new Map([
      ['NDI', [0.2, 0.4]],
      ['Monitor', [0.8, 0.8]],
      ['Inactive', [0.8, 0.8]],
    ]),
  )
  expect(meters.store.get()).toBe(first)

  // Left falls while right stays steady: left switches to release, right keeps attack.
  meters.setLevels(
    new Map([
      ['NDI', [0.05, 0.4]],
      ['Monitor', [0.8, 0.8]],
    ]),
  )
  const second = meters.store.get()
  expect(second.channels.get('NDI')).toEqual({
    ratios: [levelToMeterRatio(0.05), levelToMeterRatio(0.4)],
    directions: ['release', 'attack'],
  })
  // Unchanged Monitor keeps its exact reading object reference.
  expect(second.channels.get('Monitor')).toBe(first.channels.get('Monitor'))

  // Muting NDI removes it from active channels and estimated mix with release direction.
  meters.setInputs([mic, { ...ndi, muted: true }, monitorOnly, inactive])
  const mutedState = meters.store.get()
  expect(mutedState.channels.get('NDI')).toBeUndefined()
  expect(mutedState.mix).toBe(IDLE_METER_READING)

  // Unmuting restores NDI with attack direction.
  meters.setInputs([mic, ndi, monitorOnly, inactive])
  const unmutedState = meters.store.get()
  expect(unmutedState.channels.get('NDI')).toEqual({
    ratios: [levelToMeterRatio(0.05), levelToMeterRatio(0.4)],
    directions: ['attack', 'attack'],
  })

  // Reset clears everything cleanly.
  meters.reset()
  expect(meters.store.get().channels.size).toBe(0)
  expect(meters.store.get().mix).toBe(IDLE_METER_READING)
})
