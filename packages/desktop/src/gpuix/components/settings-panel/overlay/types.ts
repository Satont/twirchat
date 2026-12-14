import type { SettingsSectionsProps } from '../types'

export type OverlaySectionProps = Pick<
  SettingsSectionsProps,
  'local' | 'patch' | 'appFooter' | 'overlayUrl' | 'copyOverlayUrl' | 'sliderWidth'
>
