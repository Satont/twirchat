import { expect, test } from 'bun:test'

import {
  MAX_SNOWFLAKE_COUNT,
  MIN_SNOWFLAKE_COUNT,
  SNOWFLAKE_POOL,
  computeSnowflakeFrame,
  snowflakeCountForArea,
} from '../src/gpuix/components/theme-attribute/new-year/snowflakes'

test('snowflakeCountForArea handles empty areas and bounds density across viewport sizes', () => {
  expect(snowflakeCountForArea(0, 0)).toBe(0)
  expect(snowflakeCountForArea(-100, 600)).toBe(0)
  expect(snowflakeCountForArea(600, 0)).toBe(0)

  const compact = snowflakeCountForArea(360, 500)
  const standard = snowflakeCountForArea(1280, 800)
  const ultrawide = snowflakeCountForArea(3440, 1440)

  expect(compact).toBe(MIN_SNOWFLAKE_COUNT)
  expect(standard).toBeGreaterThan(compact)
  expect(standard).toBeLessThanOrEqual(MAX_SNOWFLAKE_COUNT)
  expect(ultrawide).toBe(MAX_SNOWFLAKE_COUNT)
})

test('SNOWFLAKE_POOL covers the full chat area with subtle sizing and opacity', () => {
  expect(SNOWFLAKE_POOL).toHaveLength(MAX_SNOWFLAKE_COUNT)

  const width = 1200
  const height = 800
  const count = snowflakeCountForArea(width, height)
  const frames = SNOWFLAKE_POOL.slice(0, count).map((flake) =>
    computeSnowflakeFrame(flake, 0, width, height),
  )

  expect(frames.some((frame) => frame.top < height * 0.25)).toBe(true)
  expect(frames.some((frame) => frame.top > height * 0.75)).toBe(true)
  expect(frames.some((frame) => frame.left < width * 0.25)).toBe(true)
  expect(frames.some((frame) => frame.left > width * 0.75)).toBe(true)

  for (const flake of SNOWFLAKE_POOL) {
    expect(flake.size).toBeGreaterThanOrEqual(2)
    expect(flake.size).toBeLessThanOrEqual(4)
    expect(flake.opacity).toBeGreaterThan(0)
    expect(flake.opacity).toBeLessThanOrEqual(0.32)
  }
})

test('computeSnowflakeFrame advances smoothly, wraps cleanly, and fades near vertical edges', () => {
  const flake = SNOWFLAKE_POOL[0]
  if (!flake) throw new Error('expected at least one snowflake spec')

  const width = 900
  const height = 700
  const first = computeSnowflakeFrame(flake, 0, width, height)
  const later = computeSnowflakeFrame(flake, 1, width, height)

  expect(later.top).not.toBe(first.top)
  expect(later.left).not.toBe(first.left)

  for (const elapsed of [0, 0.5, 5, 37.25, 120, 600]) {
    const frame = computeSnowflakeFrame(flake, elapsed, width, height)
    expect(frame.top).toBeGreaterThanOrEqual(-flake.size)
    expect(frame.top).toBeLessThanOrEqual(height + flake.size)
    expect(frame.left).toBeGreaterThanOrEqual(-flake.size)
    expect(frame.left).toBeLessThanOrEqual(width + flake.size)
    expect(frame.opacity).toBeGreaterThanOrEqual(0)
    expect(frame.opacity).toBeLessThanOrEqual(flake.opacity)
  }

  // Elapsed time when the flake crosses the very top edge should fade toward zero opacity.
  const verticalSpan = height + flake.size * 2
  const timeAtTopEdge = ((1 - flake.y) * verticalSpan) / flake.speedY
  const atEdge = computeSnowflakeFrame(flake, timeAtTopEdge, width, height)
  const atCenter = computeSnowflakeFrame(
    flake,
    timeAtTopEdge + (height * 0.5) / flake.speedY,
    width,
    height,
  )
  expect(atEdge.opacity).toBeLessThan(0.001)
  expect(atCenter.opacity).toBeCloseTo(flake.opacity, 5)
})
