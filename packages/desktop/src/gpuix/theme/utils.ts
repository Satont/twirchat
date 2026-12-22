import {
  APP_FONT_SIZE_DEFAULT,
  APP_FONT_SIZE_MAX,
  APP_FONT_SIZE_MIN,
  CHAT_FONT_INHERIT,
  type AppSettings,
  type CustomPalette,
  type ThemeMode,
  type ThemePreset,
} from '@twirchat/shared/types'

import { normalizePaletteColor } from '../../shared/theme-palette'
import {
  BLACK,
  DEFAULT_CUSTOM_PALETTE,
  READABLE_CACHE_CAPACITY,
  WHITE,
  darkTheme,
  lightTheme,
  platformColors,
} from './consts'
import { OPENCODE_THEME_PRESETS } from './presets'
import type {
  PresetThemeVariants,
  Theme,
  ThemeAccent,
  ThemePresetDefinition,
  ThemePresetPalette,
  ThemeResolutionSettings,
} from './types'

export { normalizePaletteColor } from '../../shared/theme-palette'

export function platformColor(platform: string): string {
  return platformColors[platform] ?? '#888888'
}

export function withAlpha(hex: string, alpha: number): string {
  let value = hex.replace('#', '')
  if (value.length === 3) {
    value = value
      .split('')
      .map((c) => c + c)
      .join('')
  }
  const r = parseInt(value.slice(0, 2), 16)
  const g = parseInt(value.slice(2, 4), 16)
  const b = parseInt(value.slice(4, 6), 16)
  if (Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b)) return hex
  return `rgba(${r}, ${g}, ${b}, ${alpha})`
}

function parseHex(color: string): [number, number, number] | null {
  const value = normalizePaletteColor(color)
  return value === null ? null : hexChannels(value)
}

function hexChannels(value: string): [number, number, number] {
  return [
    parseInt(value.slice(1, 3), 16),
    parseInt(value.slice(3, 5), 16),
    parseInt(value.slice(5, 7), 16),
  ]
}

function toHex(rgb: [number, number, number]): string {
  return `#${rgb.map((channel) => channel.toString(16).padStart(2, '0')).join('')}`
}

function mixChannels(
  from: [number, number, number],
  to: [number, number, number],
  ratio: number,
): [number, number, number] {
  return [
    Math.round(from[0] + (to[0] - from[0]) * ratio),
    Math.round(from[1] + (to[1] - from[1]) * ratio),
    Math.round(from[2] + (to[2] - from[2]) * ratio),
  ]
}

function mixHex(from: string, to: string, ratio: number): string {
  return toHex(mixChannels(hexChannels(from), hexChannels(to), ratio))
}

function linearChannel(value: number): number {
  const c = value / 255
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
}

function luminance([r, g, b]: [number, number, number]): number {
  return 0.2126 * linearChannel(r) + 0.7152 * linearChannel(g) + 0.0722 * linearChannel(b)
}

function contrast(a: number, b: number): number {
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
}

function contrastForeground(backgroundLuminance: number): string {
  return contrast(0, backgroundLuminance) >= contrast(1, backgroundLuminance) ? BLACK : WHITE
}

function mixUntilReadable(
  foreground: [number, number, number],
  backgroundLuminance: number,
  target: string,
): string {
  const targetChannels = hexChannels(target)
  const direction = target === WHITE ? 1 : -1
  for (let step = 1; step < 10; step++) {
    const mixed = mixChannels(foreground, targetChannels, step / 10)
    const mixedLuminance = luminance(mixed)
    if (
      direction * (mixedLuminance - backgroundLuminance) > 0 &&
      contrast(mixedLuminance, backgroundLuminance) >= 4.5
    ) {
      return toHex(mixed)
    }
  }
  return target
}

let readableCache = new Map<string, string>()
let previousReadableCache = new Map<string, string>()

export function readableOn(color: string, background: string): string {
  const key = `${color}|${background}`
  const cached = readableCache.get(key) ?? previousReadableCache.get(key)
  if (cached !== undefined) return cached

  const fg = parseHex(color)
  const bg = parseHex(background)
  let result = color
  if (fg && bg) {
    const bgLuminance = luminance(bg)
    if (contrast(luminance(fg), bgLuminance) < 4.5) {
      result = mixUntilReadable(fg, bgLuminance, contrastForeground(bgLuminance))
    }
  }
  if (readableCache.size >= READABLE_CACHE_CAPACITY) {
    previousReadableCache = readableCache
    readableCache = new Map()
  }
  readableCache.set(key, result)
  return result
}

export const THEME_PRESETS: readonly ThemePresetDefinition[] = [
  { id: 'dark', label: 'Dark', palette: DEFAULT_CUSTOM_PALETTE },
  {
    id: 'light',
    label: 'Light',
    palette: {
      background: lightTheme.bg,
      surface: lightTheme.surface,
      text: lightTheme.text,
      muted: lightTheme.text2,
      accent: lightTheme.navActive,
    },
  },
  {
    id: 'midnight',
    label: 'Midnight',
    palette: {
      background: '#0f1322',
      surface: '#181e32',
      text: '#ecedf8',
      muted: '#9ca6c3',
      accent: '#a5a8ff',
    },
  },
  {
    id: 'ocean',
    label: 'Ocean',
    palette: {
      background: '#101c26',
      surface: '#172936',
      text: '#e2f0f8',
      muted: '#92b1c2',
      accent: '#55cbe2',
    },
  },
  {
    id: 'forest',
    label: 'Forest',
    palette: {
      background: '#131e19',
      surface: '#1b2a22',
      text: '#e4f0e8',
      muted: '#9cb5a4',
      accent: '#80c9a2',
    },
  },
  {
    id: 'ember',
    label: 'Ember',
    palette: {
      background: '#241916',
      surface: '#30211e',
      text: '#f8ece5',
      muted: '#c6a79a',
      accent: '#ff9d70',
    },
  },
  {
    id: 'rose',
    label: 'Rose',
    palette: {
      background: '#f7eef1',
      surface: '#fff8fa',
      text: '#382331',
      muted: '#795b6d',
      accent: '#a13263',
    },
  },
  {
    id: 'paper',
    label: 'Paper',
    palette: {
      background: '#f3eee2',
      surface: '#fdf9ef',
      text: '#30281e',
      muted: '#6c6153',
      accent: '#8e512b',
    },
  },
  {
    id: 'new-year',
    label: 'New Year',
    palette: {
      background: '#141010',
      surface: '#1e1818',
      text: '#f6f1ee',
      muted: '#c8b8b4',
      accent: '#d84b4b',
      success: '#5bb37a',
      warning: '#e7c46a',
      danger: '#ef6b6b',
    },
  },
  ...OPENCODE_THEME_PRESETS,
]

function deriveTheme(palette: ThemePresetPalette): Theme {
  const { background, accent: baseAccent } = palette
  const bg = background.slice(0, 7)
  const neutral = contrastForeground(luminance(hexChannels(bg)))
  const isLight = neutral === BLACK
  const surface = readableOn(palette.surface, neutral)
  const surface2 = readableOn(mixHex(surface, neutral, 0.06), neutral)
  const navBg = isLight ? surface : mixHex(bg, BLACK, 0.15)
  const dialog = readableOn(
    isLight ? mixHex(surface, WHITE, 0.35) : mixHex(surface, WHITE, 0.035),
    neutral,
  )
  const luminances = [bg, surface, surface2, navBg, dialog].map((color) =>
    luminance(hexChannels(color)),
  )
  const limitingBackground = isLight ? Math.min(...luminances) : Math.max(...luminances)
  const foreground = (color: string): string => {
    const channels = hexChannels(color)
    const lightness = luminance(channels)
    if (
      (isLight ? lightness < limitingBackground : lightness > limitingBackground) &&
      contrast(lightness, limitingBackground) >= 4.5
    ) {
      return color
    }
    return mixUntilReadable(channels, limitingBackground, neutral)
  }
  const primary = foreground(baseAccent)
  const deep = mixHex(primary, surface, 0.15)
  const onDeep = contrastForeground(luminance(hexChannels(deep)))
  const accent: ThemeAccent = {
    primary,
    light: mixHex(primary, WHITE, 0.92),
    lightSoft: mixHex(primary, WHITE, 0.84),
    deep,
    deepHover: mixHex(deep, onDeep === WHITE ? BLACK : WHITE, 0.12),
    deep02: isLight ? '#2B2933' : '#3a3745',
    onPrimary: contrastForeground(luminance(hexChannels(primary))),
    onDeep,
    tint06: withAlpha(baseAccent, 0.06),
    tint10: withAlpha(baseAccent, 0.1),
    tint12: withAlpha(baseAccent, 0.12),
    tint15: withAlpha(baseAccent, 0.15),
    tint20: withAlpha(baseAccent, 0.2),
    tint25: withAlpha(baseAccent, 0.25),
    tint45: withAlpha(baseAccent, 0.45),
  }
  const muted = foreground(palette.muted)
  const semanticBase = isLight ? lightTheme : darkTheme
  return {
    accent,
    bg,
    windowBackground:
      background.length === 9 && !background.endsWith('ff') ? background : undefined,
    systemText: palette.systemText ? foreground(palette.systemText) : undefined,
    tabBackground: palette.tabBackground,
    activeTabBackground: palette.activeTabBackground,
    chatHeaderBackground: palette.chatHeaderBackground,
    chatInputBackground: palette.chatInputBackground,
    surface,
    surface2,
    border: mixHex(surface, neutral, 0.13),
    text: foreground(palette.text),
    text2: muted,
    navBg,
    navText: muted,
    navActive: primary,
    navHover: withAlpha(neutral, 0.06),
    navActiveBg: accent.tint15,
    scrollbar: withAlpha(neutral, 0.14),
    divider: withAlpha(neutral, 0.06),
    rowHover: withAlpha(neutral, 0.035),
    link: palette.link ? foreground(palette.link) : primary,
    dialog,
    dialogBorder: mixHex(dialog, neutral, 0.14),
    popover: dialog,
    fill: withAlpha(neutral, 0.05),
    fillHover: withAlpha(neutral, 0.09),
    hairline: withAlpha(neutral, 0.12),
    dangerText: foreground(palette.danger ?? semanticBase.dangerText),
    successText: foreground(palette.success ?? semanticBase.successText),
    warningText: foreground(palette.warning ?? semanticBase.warningText),
    isLight,
  }
}

const presetThemes = new Map<ThemePreset, PresetThemeVariants>()
const presetDefinitions = new Map<ThemePreset, ThemePresetDefinition>()
for (const preset of THEME_PRESETS) {
  const dark =
    preset.id === 'dark'
      ? darkTheme
      : preset.id === 'light'
        ? lightTheme
        : deriveTheme(preset.palette)
  const light = preset.lightPalette ? deriveTheme(preset.lightPalette) : dark
  presetThemes.set(preset.id, { dark, light })
  presetDefinitions.set(preset.id, preset)
}

export function resolvePresetPalette(
  id: AppSettings['theme'],
  mode: ThemeMode,
): CustomPalette | undefined {
  if (id === 'custom') return undefined
  const preset = presetDefinitions.get(id)
  if (!preset) return undefined
  const palette = mode === 'light' ? (preset.lightPalette ?? preset.palette) : preset.palette
  return {
    background: palette.background,
    surface: palette.surface,
    text: palette.text,
    muted: palette.muted,
    accent: palette.accent,
  }
}

let lastCustomTheme: { palette: CustomPalette; theme: Theme } | undefined

export function resolveTheme(settings: ThemeResolutionSettings | null): Theme {
  if (!settings) return darkTheme
  if (settings.theme !== 'custom') {
    const variants = presetThemes.get(settings.theme)
    return variants?.[settings.themeMode ?? 'dark'] ?? darkTheme
  }
  const palette = settings.customPalette
  if (!palette) return darkTheme
  const previous = lastCustomTheme?.palette
  if (
    lastCustomTheme &&
    previous?.background === palette.background &&
    previous.surface === palette.surface &&
    previous.text === palette.text &&
    previous.muted === palette.muted &&
    previous.accent === palette.accent &&
    previous.link === palette.link &&
    previous.systemText === palette.systemText &&
    previous.tabBackground === palette.tabBackground &&
    previous.activeTabBackground === palette.activeTabBackground &&
    previous.chatHeaderBackground === palette.chatHeaderBackground &&
    previous.chatInputBackground === palette.chatInputBackground
  ) {
    return lastCustomTheme.theme
  }
  const theme = deriveTheme(palette)
  lastCustomTheme = { palette, theme }
  return theme
}

export function fontFamily(setting: string | undefined): string | undefined {
  const trimmed = setting?.trim()
  if (!trimmed || trimmed === 'system') return undefined
  if (trimmed === 'inter') return 'Inter'
  if (trimmed === 'manrope') return 'Manrope'
  return trimmed
}

export function chatFontFamily(
  chatSetting: string | undefined,
  appSetting: string | undefined,
): string | undefined {
  const trimmed = chatSetting?.trim()
  if (!trimmed || trimmed === CHAT_FONT_INHERIT) return fontFamily(appSetting)
  return fontFamily(trimmed)
}

export function clampAppFontSize(value: number | undefined): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return APP_FONT_SIZE_DEFAULT
  return Math.max(APP_FONT_SIZE_MIN, Math.min(APP_FONT_SIZE_MAX, Math.round(value)))
}

export function scaleUiFontSize(base: number, appFontSize: number): number {
  if (appFontSize === APP_FONT_SIZE_DEFAULT) return base
  return Math.max(8, Math.round((base * appFontSize) / APP_FONT_SIZE_DEFAULT))
}
