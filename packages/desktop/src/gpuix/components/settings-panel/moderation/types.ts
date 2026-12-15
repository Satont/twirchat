import type { SettingsSectionsProps } from '../types'

export type ModerationSectionProps = Pick<
  SettingsSectionsProps,
  'local' | 'patch' | 'moderationResetKey' | 'onModerationInvalidChange'
>
