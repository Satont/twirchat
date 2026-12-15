import { useT } from '../../../hooks/use-translation'
import { SettingsSection } from '../../settings/SettingsLayout'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { TwitchSessionSettings } from './TwitchSessionSettings'

export function TwitchSessionSection() {
  const { t } = useT()
  return (
    <SettingsSection id="twitch-session" icon="twitch" title={t('settings.section.twitch-session')}>
      <RetainedSettingsEditor component={TwitchSessionSettings} />
    </SettingsSection>
  )
}
