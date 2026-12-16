import { useT } from '../../../hooks/use-translation'
import { SettingsSection } from '../../settings/SettingsLayout'
import { ChatterinoMigrationSettings } from './ChatterinoMigrationSettings'

export function MigrationSection() {
  const { t } = useT()

  return (
    <SettingsSection
      id="chatterino-import"
      icon="download"
      title={t('settings.section.chatterino-import')}
      desc={t('settings.section.chatterino-import.desc')}
    >
      <ChatterinoMigrationSettings />
    </SettingsSection>
  )
}
