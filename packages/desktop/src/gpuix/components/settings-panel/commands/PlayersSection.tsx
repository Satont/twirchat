import { useT } from '../../../hooks/use-translation'
import { SettingsSection } from '../../settings/SettingsLayout'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { PlayerSettings } from './PlayerSettings'

export function PlayersSection() {
  const { t } = useT()
  return (
    <SettingsSection
      id="players"
      icon="play"
      title={t('settings.section.players')}
      desc={t('settings.section.players.desc')}
    >
      <RetainedSettingsEditor component={PlayerSettings} />
    </SettingsSection>
  )
}
