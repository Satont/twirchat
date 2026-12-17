import { useT } from '../../../hooks/use-translation'
import { useTheme } from '../../../theme-context'
import { SettingsRow, SettingsRowControl, SettingsSection } from '../../settings/SettingsLayout'
import { Slider } from '../../ui/Forms/Slider'
import { Switch } from '../../ui/Forms/Switch'
import { ToggleGroup } from '../../ui/Forms/ToggleGroup'
import { Icon } from '../../ui/Icons/Icon'
import { ColorPicker } from '../../ui/Pickers/ColorPicker'
import { Text } from '../../ui/Texts/Text'
import { SmallInput } from './SmallInput'
import type { OverlaySectionProps } from './types'

export function OverlaySection({
  local,
  patch,
  appFooter,
  overlayUrl,
  copyOverlayUrl,
  sliderWidth,
}: OverlaySectionProps) {
  const theme = useTheme()
  const { t } = useT()

  return (
    <SettingsSection
      id="overlay"
      icon="monitor"
      title={t('settings.section.overlay')}
      desc={t('settings.section.overlay.desc')}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          gap: 10,
          backgroundColor: theme.surface2,
          borderWidth: 1,
          borderColor: theme.border,
          borderRadius: 8,
          paddingTop: 10,
          paddingBottom: 10,
          paddingLeft: 14,
          paddingRight: 14,
          marginBottom: 16,
        }}
      >
        <Text
          style={{
            flexGrow: 1,
            minWidth: 0,
            fontFamily: 'monospace',
            fontSize: 11,
            color: theme.accent.primary,
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
          }}
        >
          {overlayUrl}
        </Text>
        <div
          testId="settings-copy-url"
          onClick={copyOverlayUrl}
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 6,
            backgroundColor: theme.accent.tint12,
            borderWidth: 1,
            borderColor: theme.accent.tint25,
            borderRadius: 8,
            paddingTop: 5,
            paddingBottom: 5,
            paddingLeft: 10,
            paddingRight: 10,
            cursor: 'pointer',
            flexShrink: 0,
            hover: { backgroundColor: 'rgba(167, 139, 250, 0.22)' },
          }}
        >
          <Icon name="copy" size={14} color={theme.accent.primary} />
          <Text
            style={{
              fontSize: 12,
              fontWeight: 600,
              color: theme.accent.primary,
              whiteSpace: 'nowrap',
            }}
          >
            {t('common.copy')}
          </Text>
        </div>
      </div>

      <SettingsRow label={t('settings.overlay.port')}>
        <SmallInput
          value={String(local.overlay.port)}
          onChange={(value) => {
            if (!/^\d+$/.test(value)) return
            patch((draft) => {
              draft.overlay.port = parseInt(value, 10)
            })
          }}
        />
      </SettingsRow>

      <SettingsRow
        label={t('settings.overlay.background')}
        hint={t('settings.overlay.backgroundHint')}
      >
        <ColorPicker
          testId="overlay-background-color-picker"
          width={240}
          value={local.overlay.background}
          placeholder="transparent"
          onChange={(value) =>
            patch((draft) => {
              draft.overlay.background = value
            })
          }
        />
      </SettingsRow>

      <SettingsRow label={t('settings.overlay.textColor')}>
        <ColorPicker
          testId="overlay-text-color-picker"
          width={240}
          value={local.overlay.textColor}
          onChange={(value) =>
            patch((draft) => {
              draft.overlay.textColor = value
            })
          }
        />
      </SettingsRow>

      <SettingsRow label={t('settings.overlay.fontSize')}>
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 10,
            flexShrink: 0,
          }}
        >
          <Slider
            value={local.overlay.fontSize}
            min={11}
            max={28}
            width={sliderWidth}
            onChange={(value) =>
              patch((draft) => {
                draft.overlay.fontSize = value
              })
            }
          />
          <Text style={{ fontSize: 12, color: theme.text2, width: 36, textAlign: 'right' }}>
            {`${local.overlay.fontSize}px`}
          </Text>
        </div>
      </SettingsRow>

      <SettingsRow label={t('settings.overlay.maxMessages')}>
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 10,
            flexShrink: 0,
          }}
        >
          <Slider
            value={local.overlay.maxMessages}
            min={1}
            max={50}
            width={sliderWidth}
            onChange={(value) =>
              patch((draft) => {
                draft.overlay.maxMessages = value
              })
            }
          />
          <Text style={{ fontSize: 12, color: theme.text2, width: 36, textAlign: 'right' }}>
            {local.overlay.maxMessages}
          </Text>
        </div>
      </SettingsRow>

      <SettingsRow label={t('settings.overlay.animation')}>
        <SettingsRowControl>
          <ToggleGroup
            label={t('settings.overlay.animationLabel')}
            value={local.overlay.animation}
            options={[
              { value: 'slide', label: t('settings.overlay.animation.slide') },
              { value: 'fade', label: t('settings.overlay.animation.fade') },
              { value: 'none', label: t('settings.overlay.animation.none') },
            ]}
            onChange={(value) =>
              patch((draft) => {
                draft.overlay.animation = value
              })
            }
          />
        </SettingsRowControl>
      </SettingsRow>

      <SettingsRow label={t('settings.overlay.position')}>
        <SettingsRowControl>
          <ToggleGroup
            label={t('settings.overlay.positionLabel')}
            value={local.overlay.position}
            options={[
              { value: 'bottom', label: t('settings.overlay.position.bottom') },
              { value: 'top', label: t('settings.overlay.position.top') },
            ]}
            onChange={(value) =>
              patch((draft) => {
                draft.overlay.position = value
              })
            }
          />
        </SettingsRowControl>
      </SettingsRow>

      <SettingsRow label={t('settings.overlay.showPlatformIcon')}>
        <Switch
          checked={local.overlay.showPlatformIcon}
          onChange={(value) =>
            patch((draft) => {
              draft.overlay.showPlatformIcon = value
            })
          }
        />
      </SettingsRow>

      <SettingsRow last label={t('settings.overlay.showAvatars')}>
        <Switch
          checked={local.overlay.showAvatar}
          onChange={(value) =>
            patch((draft) => {
              draft.overlay.showAvatar = value
            })
          }
        />
      </SettingsRow>
      {appFooter('overlay')}
    </SettingsSection>
  )
}
