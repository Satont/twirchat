import { useT } from '../../../hooks/use-translation'
import { useTheme } from '../../../theme-context'
import { SettingsRow, SettingsSection } from '../../settings/SettingsLayout'
import { Switch } from '../../ui/Switch'
import { Text } from '../../ui/Text'
import type { UpdatesSectionProps } from './types'

export function UpdatesSection({
  local,
  patch,
  appFooter,
  appVersion,
  checkingUpdates,
  onCheckUpdates,
}: UpdatesSectionProps) {
  const theme = useTheme()
  const { t } = useT()

  return (
    <SettingsSection
      id="updates"
      icon="refresh"
      title={t('settings.section.updates')}
      desc={t('settings.section.updates.desc')}
    >
      <SettingsRow
        first
        label={t('settings.updates.version')}
        hint={t('settings.updates.versionHint')}
      >
        <Text style={{ fontSize: 13, color: theme.text2 }}>{appVersion}</Text>
      </SettingsRow>
      <SettingsRow label={t('settings.updates.checkNow')} hint={t('settings.updates.checkNowHint')}>
        <div
          onClick={onCheckUpdates}
          style={{
            paddingTop: 6,
            paddingBottom: 6,
            paddingLeft: 12,
            paddingRight: 12,
            borderRadius: 6,
            borderWidth: 1,
            borderColor: theme.border,
            backgroundColor: theme.surface2,
            opacity: checkingUpdates ? 0.6 : 1,
            cursor: checkingUpdates ? 'default' : 'pointer',
          }}
        >
          <Text style={{ fontSize: 13, color: theme.text }}>
            {checkingUpdates ? t('settings.updates.checking') : t('settings.updates.check')}
          </Text>
        </div>
      </SettingsRow>
      <SettingsRow last label={t('settings.updates.auto')} hint={t('settings.updates.autoHint')}>
        <Switch
          checked={local.autoCheckUpdates ?? false}
          onChange={(value) =>
            patch((draft) => {
              draft.autoCheckUpdates = value
            })
          }
        />
      </SettingsRow>
      {appFooter('updates')}
    </SettingsSection>
  )
}
