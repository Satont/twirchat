import { useT } from '../../../hooks/use-translation'
import { SettingsRow, SettingsSection } from '../../settings/SettingsLayout'
import { Switch } from '../../ui/Forms/Switch'
import type { TwirIntegrationSectionProps } from './types'

export function TwirIntegrationSection({ local, patch, appFooter }: TwirIntegrationSectionProps) {
  const { t } = useT()
  return (
    <SettingsSection
      id="twir-integration"
      icon="sparkle"
      title={t('settings.section.twir-integration')}
    >
      <SettingsRow first label={t('settings.twir.suggest')} hint={t('settings.twir.suggestHint')}>
        <Switch
          testId="twir-command-suggestions-switch"
          checked={local.twirIntegrationEnabled !== false}
          onChange={(value) =>
            patch((draft) => {
              draft.twirIntegrationEnabled = value
            })
          }
        />
      </SettingsRow>
      <SettingsRow
        last
        label={t('settings.twir.nowPlaying')}
        hint={t('settings.twir.nowPlayingHint')}
      >
        <Switch
          testId="twir-now-playing-switch"
          checked={local.twirNowPlayingEnabled === true}
          onChange={(value) =>
            patch((draft) => {
              draft.twirNowPlayingEnabled = value
            })
          }
        />
      </SettingsRow>
      {appFooter('twir-integration')}
    </SettingsSection>
  )
}
