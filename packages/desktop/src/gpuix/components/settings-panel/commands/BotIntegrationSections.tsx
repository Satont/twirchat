import { useT } from '../../../hooks/use-translation'
import { SettingsRow, SettingsSection } from '../../settings/SettingsLayout'
import { Switch } from '../../ui/Forms/Switch'
import type { CommandsSectionsProps } from './types'

export function BotIntegrationSections({ local, patch, appFooter }: CommandsSectionsProps) {
  const { t } = useT()
  return (
    <>
      <SettingsSection
        id="jeetbot-integration"
        icon="chat"
        title={t('settings.section.jeetbot-integration')}
      >
        <SettingsRow
          first
          last
          label={t('settings.jeetbot.suggest')}
          hint={t('settings.jeetbot.suggestHint')}
        >
          <Switch
            checked={local.jeetbotIntegrationEnabled !== false}
            onChange={(value) =>
              patch((draft) => {
                draft.jeetbotIntegrationEnabled = value
              })
            }
          />
        </SettingsRow>
        {appFooter('jeetbot-integration')}
      </SettingsSection>
      <SettingsSection
        id="fossabot-integration"
        icon="chat"
        title={t('settings.section.fossabot-integration')}
      >
        <SettingsRow
          first
          last
          label={t('settings.fossabot.suggest')}
          hint={t('settings.fossabot.suggestHint')}
        >
          <Switch
            checked={local.fossabotIntegrationEnabled !== false}
            onChange={(value) =>
              patch((draft) => {
                draft.fossabotIntegrationEnabled = value
              })
            }
          />
        </SettingsRow>
        {appFooter('fossabot-integration')}
      </SettingsSection>
      <SettingsSection
        id="nightbot-integration"
        icon="chat"
        title={t('settings.section.nightbot-integration')}
      >
        <SettingsRow
          first
          last
          label={t('settings.nightbot.suggest')}
          hint={t('settings.nightbot.suggestHint')}
        >
          <Switch
            checked={local.nightbotIntegrationEnabled !== false}
            onChange={(value) =>
              patch((draft) => {
                draft.nightbotIntegrationEnabled = value
              })
            }
          />
        </SettingsRow>
        {appFooter('nightbot-integration')}
      </SettingsSection>
      <SettingsSection
        id="potat-integration"
        icon="chat"
        title={t('settings.section.potat-integration')}
      >
        <SettingsRow
          first
          last
          label={t('settings.potat.suggest')}
          hint={t('settings.potat.suggestHint')}
        >
          <Switch
            checked={local.potatIntegrationEnabled !== false}
            onChange={(value) =>
              patch((draft) => {
                draft.potatIntegrationEnabled = value
              })
            }
          />
        </SettingsRow>
        {appFooter('potat-integration')}
      </SettingsSection>
      <SettingsSection
        id="supibot-integration"
        icon="chat"
        title={t('settings.section.supibot-integration')}
      >
        <SettingsRow
          first
          last
          label={t('settings.supibot.suggest')}
          hint={t('settings.supibot.suggestHint')}
        >
          <Switch
            checked={local.supibotIntegrationEnabled !== false}
            onChange={(value) =>
              patch((draft) => {
                draft.supibotIntegrationEnabled = value
              })
            }
          />
        </SettingsRow>
        {appFooter('supibot-integration')}
      </SettingsSection>
    </>
  )
}
