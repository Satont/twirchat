import type { CustomPalette } from '@twirchat/shared/types'

import type { Theme, ThemeAccent } from './types'

export const BLACK = '#000000'
export const WHITE = '#ffffff'

export const LEGACY_ACCENT: ThemeAccent = {
  primary: '#a78bfa',
  light: '#ffffff',
  lightSoft: '#f5f3ff',
  deep: '#7c3aed',
  deepHover: '#6d28d9',
  deep02: '#2B2933',
  onPrimary: BLACK,
  onDeep: WHITE,
  tint06: 'rgba(167, 139, 250, 0.06)',
  tint10: 'rgba(167, 139, 250, 0.10)',
  tint12: 'rgba(167, 139, 250, 0.12)',
  tint15: 'rgba(167, 139, 250, 0.15)',
  tint20: 'rgba(167, 139, 250, 0.20)',
  tint25: 'rgba(167, 139, 250, 0.25)',
  tint45: 'rgba(167, 139, 250, 0.45)',
}

export const darkTheme: Theme = {
  accent: LEGACY_ACCENT,
  bg: '#17161c',
  surface: '#1c1b22',
  surface2: '#25242d',
  border: '#2f2d39',
  text: '#ecebf1',
  text2: '#9896a8',
  navBg: '#121116',
  navText: 'rgba(255, 255, 255, 0.45)',
  navActive: '#ffffff',
  navHover: 'rgba(255, 255, 255, 0.06)',
  navActiveBg: 'rgba(167, 139, 250, 0.15)',
  scrollbar: 'rgba(255, 255, 255, 0.12)',
  divider: 'rgba(255, 255, 255, 0.045)',
  rowHover: 'rgba(255, 255, 255, 0.035)',
  link: '#a78bfa',
  dialog: '#211f28',
  dialogBorder: '#34323f',
  popover: '#1f1e26',
  fill: 'rgba(255, 255, 255, 0.05)',
  fillHover: 'rgba(255, 255, 255, 0.09)',
  hairline: 'rgba(255, 255, 255, 0.1)',
  dangerText: '#fca5a5',
  successText: '#86efac',
  warningText: '#fcd34d',
  isLight: false,
}

export const lightTheme: Theme = {
  accent: LEGACY_ACCENT,
  bg: '#f0eff4',
  surface: '#faf9fc',
  surface2: '#e8e7ed',
  border: '#d8d6e0',
  text: '#1c1b22',
  text2: '#6b6878',
  navBg: '#faf9fc',
  navText: 'rgba(28, 27, 34, 0.45)',
  navActive: '#7c5aea',
  navHover: 'rgba(28, 27, 34, 0.06)',
  navActiveBg: 'rgba(124, 90, 234, 0.12)',
  scrollbar: 'rgba(28, 27, 34, 0.14)',
  divider: 'rgba(28, 27, 34, 0.06)',
  rowHover: 'rgba(28, 27, 34, 0.035)',
  link: '#6d28d9',
  dialog: '#ffffff',
  dialogBorder: '#d8d6e0',
  popover: '#ffffff',
  fill: 'rgba(28, 27, 34, 0.045)',
  fillHover: 'rgba(28, 27, 34, 0.08)',
  hairline: 'rgba(28, 27, 34, 0.12)',
  dangerText: '#b91c1c',
  successText: '#15803d',
  warningText: '#a16207',
  isLight: true,
}

export const platformColors: Record<string, string> = {
  twitch: '#9146ff',
  youtube: '#ff0000',
  kick: '#53fc18',
  vkplay: '#0077ff',
}

export const semantic = {
  success: '#22c55e',
  successSoft: '#4ade80',
  successSofter: '#86efac',
  error: '#ef4444',
  errorText: '#f87171',
  errorSoft: '#fca5a5',
  warning: '#f59e0b',
  warningSoft: '#fbbf24',
  info: '#3b82f6',
  cyan: '#06b6d4',
  sevenTv: '#6441a5',
  renamed: '#818cf8',
  firstMessage: '#f59e0b',
  firstMessageSoft: '#fbbf24',
  firstMessageSofter: '#fcd34d',
}

export const elevated = {
  tooltip: '#1e1e30',
  popover: '#1a1a22',
  dialog: '#2a2a35',
  dialogBorder: '#3a3a45',
  backdrop: 'rgba(0, 0, 0, 0.6)',
}

export const DEFAULT_SELF_PING_COLOR = 'rgba(167, 139, 250, 0.15)'

export const DEFAULT_CUSTOM_PALETTE: CustomPalette = {
  background: darkTheme.bg,
  surface: darkTheme.surface,
  text: darkTheme.text,
  muted: darkTheme.text2,
  accent: darkTheme.accent.primary,
}

export const READABLE_CACHE_CAPACITY = 4096
