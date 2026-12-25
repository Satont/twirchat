import type { AppSettings, CustomPalette, ThemePreset } from '@twirchat/shared/types'

export interface ThemeAccent {
  primary: string
  light: string
  lightSoft: string
  deep: string
  deepHover: string
  deep02: string
  onPrimary: string
  onDeep: string
  tint06: string
  tint10: string
  tint12: string
  tint15: string
  tint20: string
  tint25: string
  tint45: string
}

export interface Theme {
  accent: ThemeAccent
  bg: string
  windowBackground?: string
  systemText?: string
  tabBackground?: string
  activeTabBackground?: string
  chatHeaderBackground?: string
  chatInputBackground?: string
  surface: string
  surface2: string
  border: string
  text: string
  text2: string
  navBg: string
  navText: string
  navActive: string
  /** hover fill on nav items */
  navHover: string
  /** active nav item background tint */
  navActiveBg: string
  /** subtle scrollbar-ish white tint */
  scrollbar: string
  /** hairline between chat messages */
  divider: string
  /** chat row hover fill */
  rowHover: string
  /** link text — accent tuned for ≥4.5:1 on `bg` */
  link: string
  /** modal dialog surface + its border */
  dialog: string
  dialogBorder: string
  /** popovers / dropdown menus */
  popover: string
  /** subtle neutral fill (chips, inline wells) and its hover step */
  fill: string
  fillHover: string
  /** low-contrast outline for chips and wells */
  hairline: string
  /** semantic TEXT colors, ≥4.5:1 on dialog/bg surfaces of this theme */
  dangerText: string
  successText: string
  warningText: string
  isLight: boolean
}

export interface ThemePresetPalette extends CustomPalette {
  readonly success?: string
  readonly warning?: string
  readonly danger?: string
}

export interface ThemePresetDefinition {
  readonly id: ThemePreset
  readonly label: string
  readonly palette: ThemePresetPalette
  readonly lightPalette?: ThemePresetPalette
}

export interface PresetThemeVariants {
  readonly dark: Theme
  readonly light: Theme
}

export type ThemeResolutionSettings = Pick<AppSettings, 'theme' | 'customPalette'> &
  Partial<Pick<AppSettings, 'themeMode'>>
