import {
  APP_FONT_SIZE_DEFAULT,
  APP_FONT_SIZE_MAX,
  APP_FONT_SIZE_MIN,
  CHAT_FONT_INHERIT,
} from '@twirchat/shared/types'

import { useT } from '../../../hooks/use-translation'
import { chatFontFamily, clampAppFontSize, fontFamily, scaleUiFontSize } from '../../../theme'
import { useTheme } from '../../../theme/context'
import { SettingsRow, SettingsRowControl, SettingsSection } from '../../settings/SettingsLayout'
import { Slider } from '../../ui/Forms/Slider'
import { Switch } from '../../ui/Forms/Switch'
import { ToggleGroup } from '../../ui/Forms/ToggleGroup'
import { FontPicker } from '../../ui/Pickers/FontPicker'
import { Text } from '../../ui/Texts/Text'
import { ThemeSettings } from './ThemeSettings'
import type { AppearanceSectionProps } from './types'
import { customPaletteFor } from './utils'

function StepperButton({
  label,
  ariaLabel,
  disabled,
  testId,
  onClick,
}: {
  label: string
  ariaLabel: string
  disabled: boolean
  testId: string
  onClick: () => void
}) {
  const theme = useTheme()
  return (
    <div
      testId={testId}
      role="button"
      aria-label={ariaLabel}
      aria-disabled={disabled}
      tabIndex={disabled ? undefined : 0}
      onClick={() => {
        if (!disabled) onClick()
      }}
      onKeyDown={(event) => {
        if (!disabled && (event.key === 'enter' || event.key === 'space')) {
          event.preventDefault()
          onClick()
        }
      }}
      style={{
        width: 26,
        height: 26,
        borderRadius: 6,
        borderWidth: 1,
        borderColor: theme.border,
        backgroundColor: theme.fill,
        opacity: disabled ? 0.4 : 1,
        cursor: disabled ? 'default' : 'pointer',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        flexShrink: 0,
        userSelect: 'none',
        hover: disabled ? {} : { backgroundColor: theme.fillHover },
        focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: -2 },
      }}
    >
      <Text
        style={{
          fontSize: 13,
          fontWeight: 600,
          color: theme.text,
          pointerEvents: 'none',
          userSelect: 'none',
        }}
      >
        {label}
      </Text>
    </div>
  )
}

function TypographyPreview({
  appFont,
  appFontSize,
  chatFont,
  chatFontSize,
}: {
  appFont: string
  appFontSize: number
  chatFont: string | undefined
  chatFontSize: number
}) {
  const theme = useTheme()
  const { t } = useT()
  const resolvedApp = fontFamily(appFont)
  const resolvedChat = chatFontFamily(chatFont, appFont)
  const appStyle = resolvedApp ? { fontFamily: resolvedApp } : {}
  const chatStyle = resolvedChat ? { fontFamily: resolvedChat } : {}
  const previewChatSize = Math.max(11, Math.min(18, Math.round(chatFontSize)))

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
          {`${t('settings.appearance.font.previewCard.uiLabel').toUpperCase()} · ${appFontSize}px`}
        </Text>
        <text
          style={{
            ...appStyle,
            fontSize: scaleUiFontSize(13, appFontSize),
            fontWeight: 700,
            color: theme.text,
            whiteSpace: 'normal',
          }}
        >
          {t('settings.appearance.font.picker.previewAppTitle')}
        </text>
        <text
          style={{
            ...appStyle,
            fontSize: scaleUiFontSize(11, appFontSize),
            color: theme.text2,
            whiteSpace: 'normal',
          }}
        >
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
          {`${t('settings.appearance.font.previewCard.chatLabel').toUpperCase()} · ${chatFontSize}px`}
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
            <text
              style={{
                ...chatStyle,
                fontSize: Math.max(10, Math.round(previewChatSize * 0.78)),
                color: theme.text2,
              }}
            >
              21:42
            </text>
            <text
              style={{ ...chatStyle, fontSize: previewChatSize, fontWeight: 700, color: '#53fc18' }}
            >
              pixelpanda
            </text>
          </div>
          <text
            style={{
              ...chatStyle,
              fontSize: previewChatSize,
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
  sliderWidth,
  paletteInputs,
  invalidPalette,
  selectTheme,
  selectThemeMode,
  editPalette,
  resetPalette,
}: AppearanceSectionProps) {
  const theme = useTheme()
  const { t } = useT()
  const appFontSize = clampAppFontSize(local.appFontSize)
  const setAppFontSize = (next: number) =>
    patch((draft) => {
      draft.appFontSize = clampAppFontSize(next)
    })

  return (
    <SettingsSection id="appearance" icon="brush" title={t('settings.section.appearance')}>
      <SettingsRow
        first
        inlineControl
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
      <SettingsRow inlineControl label={t('settings.appearance.showObsRemoteButton')}>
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
      <SettingsRow inlineControl label={t('settings.appearance.tabStyle')}>
        <SettingsRowControl>
          <ToggleGroup
            label={t('settings.appearance.tabStyle')}
            value={local.tabStyle ?? 'normal'}
            options={[
              {
                value: 'normal',
                label: t('settings.appearance.tabStyle.normal'),
                testId: 'tab-style-normal',
              },
              {
                value: 'compact',
                label: t('settings.appearance.tabStyle.compact'),
                testId: 'tab-style-compact',
              },
            ]}
            onChange={(value) =>
              patch((draft) => {
                draft.tabStyle = value
              })
            }
          />
        </SettingsRowControl>
      </SettingsRow>
      <SettingsRow
        inlineControl
        label={t('settings.appearance.extendWrappedTabs')}
        hint={t('settings.appearance.extendWrappedTabsHint')}
      >
        <Switch
          testId="extend-wrapped-tabs-switch"
          checked={local.extendWrappedTabs === true}
          onChange={(value) =>
            patch((draft) => {
              draft.extendWrappedTabs = value
            })
          }
        />
      </SettingsRow>
      <SettingsRow stacked label={t('settings.appearance.theme')}>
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
        label={t('settings.appearance.appFontSize')}
        hint={t('settings.appearance.appFontSizeHint')}
      >
        <SettingsRowControl>
          <div
            testId="appearance-app-font-size"
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              flexWrap: 'wrap',
              gap: 8,
            }}
          >
            <StepperButton
              testId="appearance-app-font-size-dec"
              label="−"
              ariaLabel={t('settings.appearance.appFontSize.decrease')}
              disabled={appFontSize <= APP_FONT_SIZE_MIN}
              onClick={() => setAppFontSize(appFontSize - 1)}
            />
            <Slider
              value={appFontSize}
              min={APP_FONT_SIZE_MIN}
              max={APP_FONT_SIZE_MAX}
              width={Math.min(140, sliderWidth)}
              onChange={setAppFontSize}
            />
            <StepperButton
              testId="appearance-app-font-size-inc"
              label="+"
              ariaLabel={t('settings.appearance.appFontSize.increase')}
              disabled={appFontSize >= APP_FONT_SIZE_MAX}
              onClick={() => setAppFontSize(appFontSize + 1)}
            />
            <Text
              testId="appearance-app-font-size-value"
              style={{
                fontSize: 12,
                fontWeight: 600,
                color: theme.text,
                minWidth: 36,
                textAlign: 'right',
              }}
            >
              {`${appFontSize}px`}
            </Text>
            {appFontSize !== APP_FONT_SIZE_DEFAULT ? (
              <div
                testId="appearance-app-font-size-reset"
                role="button"
                aria-label={t('settings.appearance.appFontSize.reset')}
                tabIndex={0}
                onClick={() => setAppFontSize(APP_FONT_SIZE_DEFAULT)}
                onKeyDown={(event) => {
                  if (event.key === 'enter' || event.key === 'space') {
                    event.preventDefault()
                    setAppFontSize(APP_FONT_SIZE_DEFAULT)
                  }
                }}
                style={{
                  paddingTop: 5,
                  paddingBottom: 5,
                  paddingLeft: 8,
                  paddingRight: 8,
                  borderRadius: 6,
                  borderWidth: 1,
                  borderColor: theme.border,
                  backgroundColor: theme.fill,
                  cursor: 'pointer',
                  userSelect: 'none',
                  hover: { backgroundColor: theme.fillHover },
                  focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: -2 },
                }}
              >
                <Text
                  style={{
                    fontSize: 11,
                    fontWeight: 500,
                    color: theme.text2,
                    whiteSpace: 'nowrap',
                    pointerEvents: 'none',
                    userSelect: 'none',
                  }}
                >
                  {t('settings.appearance.appFontSize.reset')}
                </Text>
              </div>
            ) : null}
          </div>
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
        <TypographyPreview
          appFont={local.fontFamily}
          appFontSize={appFontSize}
          chatFont={local.chatFontFamily}
          chatFontSize={local.fontSize}
        />
      </div>
      {appFooter('appearance')}
    </SettingsSection>
  )
}
