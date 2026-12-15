import type { AppSettings, CustomPalette } from '@twirchat/shared/types'

import { DEFAULT_CUSTOM_PALETTE, resolvePresetPalette } from '../../../theme'

export function customPaletteFor(settings: AppSettings): CustomPalette {
  return (
    settings.customPalette ??
    resolvePresetPalette(settings.theme, settings.themeMode) ??
    DEFAULT_CUSTOM_PALETTE
  )
}
