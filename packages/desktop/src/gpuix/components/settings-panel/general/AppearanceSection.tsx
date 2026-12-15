import { CHAT_FONT_INHERIT } from '@twirchat/shared/types'

import { useT } from '../../../hooks/use-translation'
import { chatFontFamily, fontFamily } from '../../../theme'
import { useTheme } from '../../../theme-context'
import { SettingsRow, SettingsRowControl, SettingsSection } from '../../settings/SettingsLayout'
import { FontPicker } from '../../ui/FontPicker'
import { Switch } from '../../ui/Switch'
import { Text } from '../../ui/Text'
import { ToggleGroup } from '../../ui/ToggleGroup'
import { ThemeSettings } from './ThemeSettings'
import type { AppearanceSectionProps } from './types'
import { customPaletteFor } from './utils'

function TypographyPreview({
  appFont,
  chatFont,
}: {
  appFont: string
  chatFont: string | undefined
}) {
  const theme = useTheme()
  const { t } = useT()
  const resolvedApp = fontFamily(appFont)
  const resolvedChat = chatFontFamily(chatFont, appFont)
  const appStyle = resolvedApp ? { fontFamily: resolvedApp } : {}
  const chatStyle = resolvedChat ? { fontFamily: resolvedChat } : {}

  return (
    <div
      testId="appearance-font-preview"
      style={{
        width: '100%',
        display: 'flex',
        flexDirection: 'row',
        flexWrap: 'wrap',
        gap: 10,
      }}
    >
      <div
        style={{
          flexGrow: 1,
          flexBasis: 240,
          minWidth: 0,
          overflow: 'hidden',
          padding: 10,
          borderRadius: 10,
          backgroundColor: theme.bg,
          borderWidth: 1,
          borderColor: theme.border,
          display: 'flex',
          flexDirection: 'column',
          gap: 4,
        }}
      >
        <Text style={{ fontSize: 10, fontWeight: 700, color: theme.text2 }}>
          {t('settings.appearance.font.previewCard.uiLabel').toUpperCase()}
        </Text>
        <text
          style={{
            ...appStyle,
            fontSize: 13,
            fontWeight: 700,
            color: theme.text,
            whiteSpace: 'normal',
          }}
        >
          {t('settings.appearance.font.picker.previewAppTitle')}
        </text>
        <text style={{ ...appStyle, fontSize: 11, color: theme.text2, whiteSpace: 'normal' }}>
          {t('settings.appearance.font.picker.previewAppBody')}
        </text>
      </div>

      <div
        style={{
          flexGrow: 1,
          flexBasis: 240,
          minWidth: 0,
          overflow: 'hidden',
          padding: 10,
          borderRadius: 10,
          backgroundColor: theme.bg,
          borderWidth: 1,
          borderColor: theme.border,
          display: 'flex',
          flexDirection: 'column',
          gap: 4,
        }}
      >
        <Text style={{ fontSize: 10, fontWeight: 700, color: theme.text2 }}>
          {t('settings.appearance.font.previewCard.chatLabel').toUpperCase()}
        </Text>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 2, minWidth: 0 }}>
          <div
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              gap: 5,
            }}
          >
            <text style={{ ...chatStyle, fontSize: 11, color: theme.text2 }}>21:42</text>
            <text style={{ ...chatStyle, fontSize: 13, fontWeight: 700, color: '#53fc18' }}>
              pixelpanda
            </text>
          </div>
          <text
            style={{
              ...chatStyle,
              fontSize: 12,
              color: theme.text,
              whiteSpace: 'normal',
            }}
          >
            {t('settings.appearance.font.picker.previewChatMessage')}
          </text>
        </div>
      </div>
    </div>
  )
}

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
      <SettingsRow
        label={t('settings.appearance.appFont')}
        hint={t('settings.appearance.appFontHint')}
      >
        <SettingsRowControl>
          <FontPicker
            testId="appearance-app-font-picker"
            mode="app"
            value={local.fontFamily}
            onChange={(value) =>
              patch((draft) => {
                draft.fontFamily = value
              })
            }
          />
        </SettingsRowControl>
      </SettingsRow>
      <SettingsRow
        last
        label={t('settings.appearance.chatFont')}
        hint={t('settings.appearance.chatFontHint')}
      >
        <SettingsRowControl>
          <FontPicker
            testId="appearance-chat-font-picker"
            mode="chat"
            value={local.chatFontFamily ?? CHAT_FONT_INHERIT}
            appFontValue={local.fontFamily}
            onChange={(value) =>
              patch((draft) => {
                draft.chatFontFamily = value
              })
            }
          />
        </SettingsRowControl>
      </SettingsRow>
      <div style={{ paddingTop: 12 }}>
        <TypographyPreview appFont={local.fontFamily} chatFont={local.chatFontFamily} />
      </div>
      {appFooter('appearance')}
    </SettingsSection>
  )
}
