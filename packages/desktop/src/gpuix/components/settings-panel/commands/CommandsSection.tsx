import { useT } from '../../../hooks/use-translation'
import { SettingsSection } from '../../settings/SettingsLayout'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { CustomCommandsSettings } from './CustomCommandsSettings'

export function CommandsSection() {
  const { t } = useT()
  return (
    <SettingsSection
      id="commands"
      icon="code"
      title={t('settings.section.commands')}
      desc={t('settings.section.commands.desc')}
    >
      <RetainedSettingsEditor component={CustomCommandsSettings} />
    </SettingsSection>
  )
}
