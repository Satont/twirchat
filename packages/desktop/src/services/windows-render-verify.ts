export interface RgbColor {
  r: number
  g: number
  b: number
}

export interface PixelRect {
  x: number
  y: number
  width: number
  height: number
}

export function parseHexRgb(hex: string): RgbColor {
  const normalized = hex.replace(/^#/u, '')
  if (!/^[a-f\d]{6}$/iu.test(normalized)) {
    throw new Error(`Expected #RRGGBB hex color, received ${hex}`)
  }
  return {
    r: Number.parseInt(normalized.slice(0, 2), 16),
    g: Number.parseInt(normalized.slice(2, 4), 16),
    b: Number.parseInt(normalized.slice(4, 6), 16),
  }
}

export function colorDistanceRgb(left: RgbColor, right: RgbColor): number {
  return Math.max(
    Math.abs(left.r - right.r),
    Math.abs(left.g - right.g),
    Math.abs(left.b - right.b),
  )
}

/**
 * Checks that an RGBA frame contains real rendered UI rather than a blank,
 * single-color, or completely black DirectX capture.
 */
export function rgbaFrameHasPaint(
  rgba: Uint8Array,
  width: number,
  height: number,
): { painted: boolean; distinctColors: number; nonBlackRatio: number } {
  if (width <= 0 || height <= 0 || rgba.length < width * height * 4) {
    return { painted: false, distinctColors: 0, nonBlackRatio: 0 }
  }
  const colors = new Set<number>()
  let sampled = 0
  let nonBlack = 0
  const stepX = Math.max(1, Math.min(8, Math.floor(width / 32) || 1))
  const stepY = Math.max(1, Math.min(8, Math.floor(height / 32) || 1))
  for (let y = 0; y < height; y += stepY) {
    for (let x = 0; x < width; x += stepX) {
      const offset = (y * width + x) * 4
      const r = rgba[offset] ?? 0
      const g = rgba[offset + 1] ?? 0
      const b = rgba[offset + 2] ?? 0
      sampled++
      if (r > 8 || g > 8 || b > 8) nonBlack++
      if (colors.size < 32) colors.add((r << 16) | (g << 8) | b)
    }
  }
  const nonBlackRatio = sampled > 0 ? nonBlack / sampled : 0
  return {
    painted: colors.size >= 8 && nonBlackRatio >= 0.05,
    distinctColors: colors.size,
    nonBlackRatio,
  }
}

/** Computes the average RGB color inside a clamped rectangle of an RGBA image. */
export function sampleRegionAverageRgb(
  rgba: Uint8Array,
  width: number,
  height: number,
  rect: PixelRect,
): RgbColor {
  const startX = Math.max(0, Math.min(width - 1, Math.floor(rect.x)))
  const startY = Math.max(0, Math.min(height - 1, Math.floor(rect.y)))
  const endX = Math.max(startX + 1, Math.min(width, Math.ceil(rect.x + rect.width)))
  const endY = Math.max(startY + 1, Math.min(height, Math.ceil(rect.y + rect.height)))
  let sumR = 0
  let sumG = 0
  let sumB = 0
  let count = 0
  for (let y = startY; y < endY; y++) {
    for (let x = startX; x < endX; x++) {
      const offset = (y * width + x) * 4
      sumR += rgba[offset] ?? 0
      sumG += rgba[offset + 1] ?? 0
      sumB += rgba[offset + 2] ?? 0
      count++
    }
  }
  if (count === 0) return { r: 0, g: 0, b: 0 }
  return {
    r: Math.round(sumR / count),
    g: Math.round(sumG / count),
    b: Math.round(sumB / count),
  }
}
