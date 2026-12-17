import { useT } from '../../../hooks/use-translation'
import { useTheme } from '../../../theme-context'
import { SettingsRow, SettingsSection } from '../../settings/SettingsLayout'
import { Switch } from '../../ui/Forms/Switch'
import { Text } from '../../ui/Texts/Text'
import { ModerationSettings } from '../../user-card-dialog/ModerationSettings'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { ModerationButtonsSettings } from './ModerationButtonsSettings'
import type { ModerationSectionProps } from './types'

export function ModerationSection({
  local,
  patch,
  moderationResetKey,
  onModerationInvalidChange,
}: ModerationSectionProps) {
  const theme = useTheme()
  const { t } = useT()

  return (
    <SettingsSection id="moderation" icon="ban" title={t('settings.section.moderation')}>
      <SettingsRow
        first
        label={t('settings.moderation.showRail')}
        hint={t('settings.moderation.showRailHint')}
      >
        <Switch
          testId="settings-show-moderation-rail"
          checked={local.showModerationRail !== false}
          onChange={(value) =>
            patch((draft) => {
              draft.showModerationRail = value
            })
          }
        />
      </SettingsRow>
      <SettingsRow
        label={t('settings.moderation.showButtons')}
        hint={t('settings.moderation.showButtonsHint')}
      >
        <Switch
          testId="settings-show-moderation-buttons"
          checked={local.showModerationButtons !== false}
          onChange={(value) =>
            patch((draft) => {
              draft.showModerationButtons = value
            })
          }
        />
      </SettingsRow>
      <ModerationButtonsSettings
        key={moderationResetKey}
        enabled={local.showModerationButtons !== false}
        buttons={local.moderationButtons}
        onChange={(nextButtons) =>
          patch((draft) => {
            draft.moderationButtons = nextButtons
          })
        }
        onInvalidChange={onModerationInvalidChange}
      />
      <Text
        style={{ fontSize: 13, fontWeight: 600, color: theme.text, marginTop: 12, marginBottom: 4 }}
      >
        {t('settings.moderation.userCardTitle')}
      </Text>
      <RetainedSettingsEditor component={ModerationSettings} />
    </SettingsSection>
  )
}
