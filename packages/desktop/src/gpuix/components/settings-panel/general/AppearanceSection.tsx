import { useT } from '../../../hooks/use-translation'
import { SettingsRow, SettingsRowControl, SettingsSection } from '../../settings/SettingsLayout'
import { Switch } from '../../ui/Switch'
import { ToggleGroup } from '../../ui/ToggleGroup'
import { ThemeSettings } from './ThemeSettings'
import type { AppearanceSectionProps } from './types'
import { customPaletteFor } from './utils'

export function AppearanceSection({
  local,
  patch,
  appFooter,
  paletteInputs,
  invalidPalette,
  selectTheme,
  selectThemeMode,
  editPalette,
  resetPalette,
}: AppearanceSectionProps) {
  const { t } = useT()

  return (
    <SettingsSection id="appearance" icon="brush" title={t('settings.section.appearance')}>
      <SettingsRow
        first
        label={t('settings.appearance.language')}
        hint={t('settings.appearance.languageHint')}
      >
        <SettingsRowControl>
          <ToggleGroup
            label={t('settings.appearance.language')}
            value={local.language}
            options={[
              { value: 'en', label: t('common.language.en') },
              { value: 'ru', label: t('common.language.ru') },
            ]}
            onChange={(value) =>
              patch((draft) => {
                draft.language = value
              })
            }
          />
        </SettingsRowControl>
      </SettingsRow>
      <SettingsRow label={t('settings.appearance.showObsRemoteButton')}>
        <Switch
          testId="show-obs-remote-button-switch"
          checked={local.showObsRemoteButton === true}
          onChange={(value) =>
            patch((draft) => {
              draft.showObsRemoteButton = value
            })
          }
        />
      </SettingsRow>
      <SettingsRow label="">
        <ThemeSettings
          value={local.theme}
          mode={local.themeMode}
          palette={customPaletteFor(local)}
          inputs={paletteInputs}
          invalid={invalidPalette}
          onSelect={selectTheme}
          onModeChange={selectThemeMode}
          onEdit={editPalette}
          onReset={resetPalette}
        />
      </SettingsRow>
      <SettingsRow last label={t('settings.appearance.font')}>
        <SettingsRowControl>
          <ToggleGroup
            label={t('settings.appearance.fontFamily')}
            value={local.fontFamily}
            options={[
              { value: 'inter', label: t('settings.appearance.font.inter') },
              { value: 'manrope', label: t('settings.appearance.font.manrope') },
              { value: 'system', label: t('settings.appearance.font.system') },
            ]}
            onChange={(value) =>
              patch((draft) => {
                draft.fontFamily = value
              })
            }
          />
        </SettingsRowControl>
      </SettingsRow>
      {appFooter('appearance')}
    </SettingsSection>
  )
}
