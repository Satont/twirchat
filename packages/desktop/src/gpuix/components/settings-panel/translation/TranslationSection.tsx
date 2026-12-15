import { useT } from '../../../hooks/use-translation'
import { SettingsSection } from '../../settings/SettingsLayout'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { TranslationSettings } from './TranslationSettings'

export function TranslationSection() {
  const { t } = useT()
  return (
    <SettingsSection id="translation" icon="globe" title={t('settings.section.translation')}>
      <RetainedSettingsEditor component={TranslationSettings} />
    </SettingsSection>
  )
}
