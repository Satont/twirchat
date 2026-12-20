import { expect, test } from 'bun:test'

import {
  colorDistanceRgb,
  parseHexRgb,
  rgbaFrameHasPaint,
  sampleRegionAverageRgb,
} from '../src/services/windows-render-verify'

test('parses #RRGGBB colors and computes channel distance', () => {
  expect(parseHexRgb('#121116')).toEqual({ r: 18, g: 17, b: 22 })
  expect(parseHexRgb('#faf9fc')).toEqual({ r: 250, g: 249, b: 252 })
  expect(() => parseHexRgb('#fff')).toThrow()
  expect(colorDistanceRgb({ r: 18, g: 17, b: 22 }, { r: 20, g: 16, b: 25 })).toBe(3)
})

test('detects blank vs painted RGBA frames and samples region averages', () => {
  const width = 64
  const height = 64
  const blank = new Uint8Array(width * height * 4)
  expect(rgbaFrameHasPaint(blank, width, height).painted).toBe(false)

  const painted = new Uint8Array(width * height * 4)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const offset = (y * width + x) * 4
      if (y < 20) {
        painted[offset] = 18
        painted[offset + 1] = 17
        painted[offset + 2] = 22
      } else {
        painted[offset] = (x * 4) & 255
        painted[offset + 1] = (y * 4) & 255
        painted[offset + 2] = ((x + y) * 3) & 255
      }
      painted[offset + 3] = 255
    }
  }
  const result = rgbaFrameHasPaint(painted, width, height)
  expect(result.painted).toBe(true)
  expect(result.distinctColors).toBeGreaterThanOrEqual(8)

  const topBar = sampleRegionAverageRgb(painted, width, height, {
    x: 4,
    y: 4,
    width: 40,
    height: 12,
  })
  expect(topBar).toEqual({ r: 18, g: 17, b: 22 })
})
