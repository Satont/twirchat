export interface SnowflakeSpec {
  readonly id: number
  /** Normalized initial horizontal position in [0, 1). */
  readonly x: number
  /** Normalized initial vertical phase in [0, 1). */
  readonly y: number
  /** Flake diameter in px. */
  readonly size: number
  /** Peak opacity in (0, 1]. */
  readonly opacity: number
  /** Downward fall speed in px/s. */
  readonly speedY: number
  /** Steady horizontal breeze in px/s. */
  readonly driftX: number
  /** Sinusoidal horizontal sway amplitude in px. */
  readonly swayAmplitude: number
  /** Sinusoidal horizontal sway angular speed in rad/s. */
  readonly swaySpeed: number
  /** Sinusoidal horizontal sway phase offset in radians. */
  readonly swayPhase: number
}

export interface SnowflakeFrame {
  readonly id: number
  readonly left: number
  readonly top: number
  readonly size: number
  readonly opacity: number
}

export const SNOW_FRAME_INTERVAL_MS = 40
export const MIN_SNOWFLAKE_COUNT = 18
export const MAX_SNOWFLAKE_COUNT = 52

const AREA_PER_FLAKE = 24_000
const MAX_VERTICAL_FADE_PX = 48
const VERTICAL_FADE_RATIO = 0.15

const GOLDEN_RATIO_CONJUGATE = 0.6180339887498949
const PLASTIC_RATIO_Y = 0.7548776662466927

interface DepthLayer {
  readonly size: number
  readonly minOpacity: number
  readonly maxOpacity: number
  readonly minSpeedY: number
  readonly maxSpeedY: number
  readonly minSwayAmplitude: number
  readonly maxSwayAmplitude: number
}

const FAR_LAYER: DepthLayer = {
  size: 2,
  minOpacity: 0.1,
  maxOpacity: 0.15,
  minSpeedY: 12,
  maxSpeedY: 18,
  minSwayAmplitude: 6,
  maxSwayAmplitude: 12,
}

const MID_LAYER: DepthLayer = {
  size: 3,
  minOpacity: 0.16,
  maxOpacity: 0.23,
  minSpeedY: 18,
  maxSpeedY: 25,
  minSwayAmplitude: 10,
  maxSwayAmplitude: 18,
}

const NEAR_LAYER: DepthLayer = {
  size: 4,
  minOpacity: 0.22,
  maxOpacity: 0.3,
  minSpeedY: 24,
  maxSpeedY: 32,
  minSwayAmplitude: 14,
  maxSwayAmplitude: 24,
}

const LAYER_CYCLE: readonly DepthLayer[] = [
  FAR_LAYER,
  MID_LAYER,
  FAR_LAYER,
  MID_LAYER,
  FAR_LAYER,
  NEAR_LAYER,
]

function fract(value: number): number {
  return value - Math.floor(value)
}

function unitNoise(index: number, salt: number): number {
  return fract(Math.sin((index + 1) * 12.9898 + salt * 78.233) * 43758.5453)
}

function lerp(min: number, max: number, t: number): number {
  return min + (max - min) * t
}

function clamp01(value: number): number {
  if (value <= 0) return 0
  if (value >= 1) return 1
  return value
}

function positiveMod(value: number, modulus: number): number {
  return ((value % modulus) + modulus) % modulus
}

function buildSnowflakePool(count: number): readonly SnowflakeSpec[] {
  const pool: SnowflakeSpec[] = []
  for (let i = 0; i < count; i++) {
    const layer = LAYER_CYCLE[i % LAYER_CYCLE.length] ?? FAR_LAYER
    pool.push({
      id: i,
      // Low-discrepancy coordinates keep any prefix evenly distributed across the chat.
      x: fract(0.17 + i * GOLDEN_RATIO_CONJUGATE),
      y: fract(0.31 + i * PLASTIC_RATIO_Y),
      size: layer.size,
      opacity: lerp(layer.minOpacity, layer.maxOpacity, unitNoise(i, 1)),
      speedY: lerp(layer.minSpeedY, layer.maxSpeedY, unitNoise(i, 2)),
      driftX: lerp(-3, 7, unitNoise(i, 3)),
      swayAmplitude: lerp(layer.minSwayAmplitude, layer.maxSwayAmplitude, unitNoise(i, 4)),
      swaySpeed: lerp(0.35, 0.75, unitNoise(i, 5)),
      swayPhase: unitNoise(i, 6) * Math.PI * 2,
    })
  }
  return pool
}

export const SNOWFLAKE_POOL: readonly SnowflakeSpec[] = buildSnowflakePool(MAX_SNOWFLAKE_COUNT)

export function snowflakeCountForArea(width: number, height: number): number {
  if (width <= 0 || height <= 0) return 0
  const target = Math.round((width * height) / AREA_PER_FLAKE)
  return Math.max(MIN_SNOWFLAKE_COUNT, Math.min(MAX_SNOWFLAKE_COUNT, target))
}

export function computeSnowflakeFrame(
  flake: SnowflakeSpec,
  elapsedSeconds: number,
  width: number,
  height: number,
): SnowflakeFrame {
  const verticalSpan = height + flake.size * 2
  const horizontalSpan = width + flake.size * 2

  const wrappedY = positiveMod(flake.y * verticalSpan + elapsedSeconds * flake.speedY, verticalSpan)
  const top = wrappedY - flake.size

  const sway = Math.sin(elapsedSeconds * flake.swaySpeed + flake.swayPhase) * flake.swayAmplitude
  const rawX = flake.x * horizontalSpan + elapsedSeconds * flake.driftX + sway
  const left = positiveMod(rawX, horizontalSpan) - flake.size

  const fadeZone = Math.min(MAX_VERTICAL_FADE_PX, height * VERTICAL_FADE_RATIO)
  const topFade = fadeZone > 0 ? clamp01((top + flake.size) / fadeZone) : 1
  const bottomFade = fadeZone > 0 ? clamp01((height - top) / fadeZone) : 1
  const opacity = flake.opacity * Math.min(topFade, bottomFade)

  return {
    id: flake.id,
    left,
    top,
    size: flake.size,
    opacity,
  }
}
