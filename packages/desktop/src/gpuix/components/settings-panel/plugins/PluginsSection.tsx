import { useT } from '../../../hooks/use-translation'
import { SettingsSection } from '../../settings/SettingsLayout'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { PluginSettings } from './PluginSettings'

export function PluginsSection() {
  const { t } = useT()
  return (
    <SettingsSection id="plugins" icon="sliders" title={t('settings.section.plugins')}>
      <RetainedSettingsEditor component={PluginSettings} />
    </SettingsSection>
  )
}
