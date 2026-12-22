import type { CustomPalette, ThemeMode, ThemePreset } from '@twirchat/shared/types'

import { normalizePaletteColor } from '../../shared/theme-palette'

export const DEFAULT_HIGHLIGHT_HEX = '#7f24247f'

/**
 * Converts a Qt/Chatterino color string to CSS `#RRGGBB` or `#RRGGBBAA`.
 *
 * Qt's `QColor::HexArgb` serializes 8-digit hex strings as `#AARRGGBB` (alpha first),
 * whereas CSS and TwirChat highlight rules expect `#RRGGBBAA` (alpha last).
 */
export function convertQtColorToCssHex(raw: string | undefined, fallback?: string): string | null {
  if (typeof raw !== 'string') return fallback ?? null
  const trimmed = raw.trim()
  if (!trimmed || trimmed.toLowerCase() === 'none' || trimmed.toLowerCase() === 'transparent') {
    return fallback ?? null
  }
  const hex8 = /^#([\da-f]{2})([\da-f]{2})([\da-f]{2})([\da-f]{2})$/iu.exec(trimmed)
  if (hex8) {
    const [, alpha, red, green, blue] = hex8
    if (alpha && red && green && blue) {
      return `#${red}${green}${blue}${alpha}`.toLowerCase()
    }
  }
  const hex6 = /^#([\da-f]{6})$/iu.exec(trimmed)
  if (hex6?.[1]) {
    return `#${hex6[1].toLowerCase()}`
  }
  const hex3 = /^#([\da-f])([\da-f])([\da-f])$/iu.exec(trimmed)
  if (hex3) {
    const [, red, green, blue] = hex3
    if (red && green && blue) {
      return `#${red}${red}${green}${green}${blue}${blue}`.toLowerCase()
    }
  }
  return fallback ?? null
}

/**
 * Converts a Qt/Chatterino color string to CSS `rgba(r, g, b, a)` for self-ping backgrounds.
 */
export function convertQtColorToRgba(raw: string | undefined): string | null {
  const cssHex = convertQtColorToCssHex(raw)
  if (!cssHex) return null
  const hex = cssHex.slice(1)
  const red = Number.parseInt(hex.slice(0, 2), 16)
  const green = Number.parseInt(hex.slice(2, 4), 16)
  const blue = Number.parseInt(hex.slice(4, 6), 16)
  const alphaByte = hex.length === 8 ? Number.parseInt(hex.slice(6, 8), 16) : 51
  if (!Number.isFinite(red) || !Number.isFinite(green) || !Number.isFinite(blue)) return null
  const alpha = Math.round((alphaByte / 255) * 100) / 100
  return `rgba(${red}, ${green}, ${blue}, ${alpha})`
}

/** Strips alpha from a Qt color so it matches opaque `#RRGGBB` fields (tab colors, palettes). */
export function convertQtColorToOpaqueHex(raw: string | undefined): string | null {
  const cssHex = convertQtColorToCssHex(raw)
  if (!cssHex) return null
  return normalizePaletteColor(cssHex.slice(0, 7))
}

export function mapChatterinoThemeName(
  rawName: string | undefined,
): { theme: ThemePreset; themeMode: ThemeMode } | null {
  if (typeof rawName !== 'string') return null
  const normalized = rawName.trim().toLowerCase()
  if (!normalized || normalized === 'system') return null
  if (normalized === 'white' || normalized === 'light') {
    return { theme: normalized === 'white' ? 'paper' : 'light', themeMode: 'light' }
  }
  if (normalized === 'black' || normalized === 'new-black') {
    return { theme: 'midnight', themeMode: 'dark' }
  }
  if (normalized === 'dark' || normalized === 'new-dark') {
    return { theme: 'dark', themeMode: 'dark' }
  }
  if (normalized === 'dark-mint') {
    return { theme: 'forest', themeMode: 'dark' }
  }
  if (normalized.includes('catppuccin')) {
    if (normalized.includes('frappe')) return { theme: 'catppuccin-frappe', themeMode: 'dark' }
    if (normalized.includes('macchiato')) {
      return { theme: 'catppuccin-macchiato', themeMode: 'dark' }
    }
    return { theme: 'catppuccin', themeMode: 'dark' }
  }
  if (normalized.includes('dracula')) return { theme: 'dracula', themeMode: 'dark' }
  if (normalized.includes('nord')) return { theme: 'nord', themeMode: 'dark' }
  if (normalized.includes('gruvbox')) return { theme: 'gruvbox', themeMode: 'dark' }
  if (normalized.includes('tokyonight') || normalized.includes('tokyo-night')) {
    return { theme: 'tokyonight', themeMode: 'dark' }
  }
  if (normalized.includes('monokai')) return { theme: 'monokai', themeMode: 'dark' }
  if (normalized.includes('rose') && normalized.includes('pine')) {
    return { theme: 'rosepine', themeMode: 'dark' }
  }
  if (normalized.includes('solarized')) return { theme: 'solarized', themeMode: 'dark' }
  if (normalized.includes('everforest')) return { theme: 'everforest', themeMode: 'dark' }
  if (normalized.includes('kanagawa')) return { theme: 'kanagawa', themeMode: 'dark' }
  if (normalized.includes('onedark') || normalized.includes('one-dark')) {
    return { theme: 'one-dark', themeMode: 'dark' }
  }
  if (normalized.includes('ayu')) return { theme: 'ayu', themeMode: 'dark' }
  if (normalized.includes('github')) return { theme: 'github', themeMode: 'dark' }
  if (normalized.includes('synthwave')) return { theme: 'synthwave84', themeMode: 'dark' }
  return null
}

function getNestedString(root: unknown, path: readonly string[]): string | undefined {
  let current: unknown = root
  for (const key of path) {
    if (!current || typeof current !== 'object' || Array.isArray(current)) return undefined
    current = Reflect.get(current, key)
  }
  return typeof current === 'string' ? current : undefined
}

/**
 * Extracts a TwirChat `CustomPalette` from a Chatterino custom theme JSON file (`Themes/<name>.json`).
 */
export function parseChatterinoThemeJson(
  raw: unknown,
): { palette: CustomPalette; themeMode: ThemeMode } | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null
  const background =
    convertQtColorToCssHex(getNestedString(raw, ['colors', 'splits', 'background'])) ??
    convertQtColorToCssHex(getNestedString(raw, ['colors', 'window', 'background'])) ??
    convertQtColorToCssHex(getNestedString(raw, ['colors', 'messages', 'backgrounds', 'regular']))
  const surface = convertQtColorToOpaqueHex(
    getNestedString(raw, ['colors', 'splits', 'header', 'background']) ??
      getNestedString(raw, ['colors', 'splits', 'input', 'background']) ??
      getNestedString(raw, ['colors', 'messages', 'backgrounds', 'alternate']),
  )
  const text = convertQtColorToOpaqueHex(
    getNestedString(raw, ['colors', 'messages', 'textColors', 'regular']),
  )
  const muted = convertQtColorToOpaqueHex(
    getNestedString(raw, ['colors', 'messages', 'textColors', 'system']) ??
      getNestedString(raw, ['colors', 'messages', 'textColors', 'chatPlaceholder']),
  )
  const accent = convertQtColorToOpaqueHex(
    getNestedString(raw, ['colors', 'accent']) ??
      getNestedString(raw, ['colors', 'messages', 'textColors', 'link']),
  )
  if (!background || !surface || !text || !muted || !accent) return null
  const iconTheme = getNestedString(raw, ['metadata', 'iconTheme'])?.toLowerCase()
  const themeMode: ThemeMode = iconTheme === 'dark' ? 'light' : 'dark'
  const link = convertQtColorToOpaqueHex(
    getNestedString(raw, ['colors', 'messages', 'textColors', 'link']),
  )
  const tabBackground = convertQtColorToCssHex(
    getNestedString(raw, ['colors', 'tabs', 'regular', 'backgrounds', 'regular']),
  )
  const activeTabBackground = convertQtColorToCssHex(
    getNestedString(raw, ['colors', 'tabs', 'selected', 'backgrounds', 'regular']),
  )
  const header = convertQtColorToCssHex(
    getNestedString(raw, ['colors', 'splits', 'header', 'background']),
  )
  const input = convertQtColorToCssHex(
    getNestedString(raw, ['colors', 'splits', 'input', 'background']),
  )
  return {
    palette: {
      background,
      surface,
      text,
      muted,
      accent,
      ...(link ? { link } : {}),
      ...(tabBackground ? { tabBackground } : {}),
      ...(activeTabBackground ? { activeTabBackground } : {}),
      ...(header && header !== surface ? { chatHeaderBackground: header } : {}),
      ...(input ? { chatInputBackground: input } : {}),
    },
    themeMode,
  }
}
