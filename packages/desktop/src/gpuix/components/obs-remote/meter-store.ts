import type { MotionTransition } from '@gpuix/react'

import type { ObsAudioInput, ObsAudioMeterLevels } from '../../../services/obs-remote'
import { createStore, type Store } from '../../../state/create-store'

export const METER_MIN_DB = -60
export const METER_YELLOW_DB = -20
export const METER_RED_DB = -9

export const METER_GREEN_RATIO = (METER_YELLOW_DB - METER_MIN_DB) / -METER_MIN_DB
export const METER_YELLOW_RATIO = (METER_RED_DB - METER_YELLOW_DB) / -METER_MIN_DB

export const METER_ATTACK_TRANSITION = {
  duration: 0.055,
  ease: 'linear',
} satisfies MotionTransition

export const METER_RELEASE_TRANSITION = {
  duration: 0.14,
  ease: 'easeOut',
} satisfies MotionTransition

export type MeterDirection = 'attack' | 'release'

export interface MeterReading {
  readonly ratios: readonly [number, number]
  readonly directions: readonly [MeterDirection, MeterDirection]
}

export interface ObsMeterState {
  readonly channels: ReadonlyMap<string, MeterReading>
  readonly mix: MeterReading
}

export interface ObsMeterStore {
  readonly store: Store<ObsMeterState>
  setInputs(inputs: readonly ObsAudioInput[]): void
  setLevels(levels: ObsAudioMeterLevels): void
  reset(): void
}

export const IDLE_METER_READING: MeterReading = {
  ratios: [0, 0],
  directions: ['release', 'release'],
}

const EMPTY_LEVELS: ObsAudioMeterLevels = new Map()
const EMPTY_CHANNELS: ReadonlyMap<string, MeterReading> = new Map()
const EMPTY_METER_STATE: ObsMeterState = {
  channels: EMPTY_CHANNELS,
  mix: IDLE_METER_READING,
}

export function levelToMeterRatio(level: number): number {
  if (!Number.isFinite(level) || level <= 0) return 0
  const db = 20 * Math.log10(level)
  if (db <= METER_MIN_DB) return 0
  const clamped = Math.min(1, (db - METER_MIN_DB) / -METER_MIN_DB)
  return Math.round(clamped * 1000) / 1000
}

export function meterRatioToWidth(ratio: number, trackWidth: number): number {
  if (!Number.isFinite(ratio) || ratio <= 0 || trackWidth <= 0) return 0
  return Math.min(trackWidth, Math.round(ratio * trackWidth * 4) / 4)
}

export function meterTransitionForDirection(direction: MeterDirection): MotionTransition {
  return direction === 'attack' ? METER_ATTACK_TRANSITION : METER_RELEASE_TRANSITION
}

function nextDirection(
  previousRatio: number,
  nextRatio: number,
  previous: MeterDirection,
): MeterDirection {
  if (nextRatio > previousRatio) return 'attack'
  if (nextRatio < previousRatio) return 'release'
  return previous
}

function nextReading(previous: MeterReading, leftLevel: number, rightLevel: number): MeterReading {
  const leftRatio = levelToMeterRatio(leftLevel)
  const rightRatio = levelToMeterRatio(rightLevel)
  if (leftRatio === 0 && rightRatio === 0) return IDLE_METER_READING
  if (leftRatio === previous.ratios[0] && rightRatio === previous.ratios[1]) return previous
  return {
    ratios: [leftRatio, rightRatio],
    directions: [
      nextDirection(previous.ratios[0], leftRatio, previous.directions[0]),
      nextDirection(previous.ratios[1], rightRatio, previous.directions[1]),
    ],
  }
}

export function createObsMeterStore(): ObsMeterStore {
  const store = createStore<ObsMeterState>(EMPTY_METER_STATE)
  let currentInputs: readonly ObsAudioInput[] = []
  let currentLevels: ObsAudioMeterLevels = EMPTY_LEVELS

  function recompute(): void {
    const previousState = store.get()
    const mutedNames = new Set<string>()
    for (const input of currentInputs) {
      if (input.muted) mutedNames.add(input.name)
    }

    const nextChannels = new Map<string, MeterReading>()
    let channelsChanged = false
    for (const [name, raw] of currentLevels) {
      if (mutedNames.has(name) || raw.length === 0) continue
      const left = raw[0] ?? 0
      const right = raw[1] ?? raw[0] ?? 0
      const previous = previousState.channels.get(name) ?? IDLE_METER_READING
      const reading = nextReading(previous, left, right)
      if (reading !== IDLE_METER_READING) nextChannels.set(name, reading)
      if (reading !== previous) channelsChanged = true
    }
    if (nextChannels.size !== previousState.channels.size) channelsChanged = true

    let leftSum = 0
    let rightSum = 0
    for (const input of currentInputs) {
      if (input.muted || !input.active || input.monitoring === 'OBS_MONITORING_TYPE_MONITOR_ONLY')
        continue
      const raw = currentLevels.get(input.name)
      if (!raw || raw.length === 0) continue
      const left = raw[0] ?? 0
      const right = raw[1] ?? raw[0] ?? 0
      leftSum += left * left
      rightSum += right * right
    }
    const nextMix = nextReading(previousState.mix, Math.sqrt(leftSum), Math.sqrt(rightSum))

    if (!channelsChanged && nextMix === previousState.mix) return
    store.set({
      channels: channelsChanged
        ? nextChannels.size > 0
          ? nextChannels
          : EMPTY_CHANNELS
        : previousState.channels,
      mix: nextMix,
    })
  }

  return {
    store,
    setInputs(inputs) {
      currentInputs = inputs
      recompute()
    },
    setLevels(levels) {
      currentLevels = levels
      recompute()
    },
    reset() {
      currentInputs = []
      currentLevels = EMPTY_LEVELS
      store.set(EMPTY_METER_STATE)
    },
  }
}
