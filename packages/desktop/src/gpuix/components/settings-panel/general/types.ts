import type { SettingsSectionsProps } from '../types'

export type AppearanceSectionProps = Pick<
  SettingsSectionsProps,
  | 'local'
  | 'patch'
  | 'appFooter'
  | 'paletteInputs'
  | 'invalidPalette'
  | 'selectTheme'
  | 'selectThemeMode'
  | 'editPalette'
  | 'resetPalette'
>

export type UpdatesSectionProps = Pick<
  SettingsSectionsProps,
  'local' | 'patch' | 'appFooter' | 'appVersion' | 'checkingUpdates' | 'onCheckUpdates'
>
