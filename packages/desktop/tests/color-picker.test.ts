import { expect, test } from 'bun:test'

import { hsvToRgb, parseColor, serializeColor } from '../src/gpuix/components/ui/ColorPicker'

test('stored color formats round-trip through the picker', () => {
  const values = [
    '#a78bfa',
    '#a78bfa80',
    'rgb(167, 139, 250)',
    'rgba(167, 139, 250, 0.15)',
    'transparent',
  ]
  for (const value of values) {
    const parsed = parseColor(value)
    expect(parsed).not.toBeNull()
    if (!parsed) continue
    expect(serializeColor(parsed.hsva, parsed.format)).toBe(value)
  }
})

test('invalid color strings are rejected', () => {
  expect(parseColor('red')).toBeNull()
  expect(parseColor('#12345')).toBeNull()
  expect(parseColor('rgba(300, 0, 0, 1)')).toBeNull()
  expect(parseColor('rgba(1, 2, 3, nope)')).toBeNull()
})

test('hue conversion covers the full circle', () => {
  expect(hsvToRgb({ h: 0, s: 1, v: 1, a: 1 })).toEqual([255, 0, 0])
  expect(hsvToRgb({ h: 120, s: 1, v: 1, a: 1 })).toEqual([0, 255, 0])
  expect(hsvToRgb({ h: 240, s: 1, v: 1, a: 1 })).toEqual([0, 0, 255])
  expect(hsvToRgb({ h: 360, s: 1, v: 1, a: 1 })).toEqual([255, 0, 0])
})
