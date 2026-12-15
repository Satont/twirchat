import { useT } from '../../../hooks/use-translation'
import { SettingsSection } from '../../settings/SettingsLayout'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { IntegrationSettings } from './IntegrationSettings'

export function IntegrationsSection() {
  const { t } = useT()
  return (
    <SettingsSection id="integrations" icon="globe" title={t('settings.section.integrations')}>
      <RetainedSettingsEditor component={IntegrationSettings} />
    </SettingsSection>
  )
}
