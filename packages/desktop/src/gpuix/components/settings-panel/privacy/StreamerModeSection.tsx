import { useT } from '../../../hooks/use-translation'
import { SettingsSection } from '../../settings/SettingsLayout'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { StreamerModeSettings } from './StreamerModeSettings'

export function StreamerModeSection() {
  const { t } = useT()
  return (
    <SettingsSection
      id="streamer-mode"
      icon="eye"
      title={t('settings.section.streamer-mode')}
      desc={t('settings.section.streamer-mode.desc')}
    >
      <RetainedSettingsEditor component={StreamerModeSettings} />
    </SettingsSection>
  )
}
