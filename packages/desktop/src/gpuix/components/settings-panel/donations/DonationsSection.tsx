import { useT } from '../../../hooks/use-translation'
import { SettingsSection } from '../../settings/SettingsLayout'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { DonationSettings } from './DonationSettings'

export function DonationsSection() {
  const { t } = useT()
  return (
    <SettingsSection id="donations" icon="gift" title={t('settings.section.donations')}>
      <RetainedSettingsEditor component={DonationSettings} />
    </SettingsSection>
  )
}
