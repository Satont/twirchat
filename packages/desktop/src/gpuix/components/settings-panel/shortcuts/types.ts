import type { SettingsSectionsProps } from '../types'

export type ShortcutsSectionProps = Pick<
  SettingsSectionsProps,
  'local' | 'appFooter' | 'recordingAction' | 'setRecordingAction'
>
