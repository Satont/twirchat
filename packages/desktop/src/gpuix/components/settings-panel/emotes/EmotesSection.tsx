import { useT } from '../../../hooks/use-translation'
import { SettingsSection } from '../../settings/SettingsLayout'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { EmoteProviderSettings } from './EmoteProviderSettings'

export function EmotesSection() {
  const { t } = useT()
  return (
    <SettingsSection id="emotes" icon="smile" title={t('settings.section.emotes')}>
      <RetainedSettingsEditor component={EmoteProviderSettings} />
    </SettingsSection>
  )
}
