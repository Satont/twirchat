import { useT } from '../../../hooks/use-translation'
import { formatKeyCombo } from '../../../state/hotkeys'
import { useTheme } from '../../../theme/context'
import { SettingsRow, SettingsSection } from '../../settings/SettingsLayout'
import { Text } from '../../ui/Texts/Text'
import { HotkeySettings as ActionHotkeySettings } from './HotkeySettings'
import type { ShortcutsSectionProps } from './types'
import { HOTKEYS_CONFIG } from './utils'

export function ShortcutsSection({
  local,
  appFooter,
  recordingAction,
  setRecordingAction,
}: ShortcutsSectionProps) {
  const theme = useTheme()
  const { t } = useT()

  return (
    <SettingsSection id="shortcuts" icon="settings" title={t('settings.section.shortcuts')}>
      <ActionHotkeySettings />
      <Text style={{ fontSize: 12, fontWeight: 600, color: theme.text, marginTop: 8 }}>
        {t('settings.shortcuts.navigation')}
      </Text>
      <Text style={{ fontSize: 11, color: theme.text2 }}>
        {t('settings.shortcuts.navigationHint')}
      </Text>
      {HOTKEYS_CONFIG.map((config, index) => {
        const recording = recordingAction === config.action
        return (
          <SettingsRow
            key={config.action}
            first={index === 0}
            last={index === HOTKEYS_CONFIG.length - 1}
            label={t(config.labelKey)}
            hint={t(config.descriptionKey)}
          >
            <div
              onClick={() => setRecordingAction(config.action)}
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                minWidth: 100,
                paddingTop: 4,
                paddingBottom: 4,
                paddingLeft: 10,
                paddingRight: 10,
                backgroundColor: recording ? theme.accent.tint10 : theme.surface2,
                borderWidth: 1,
                borderColor: recording ? theme.accent.primary : theme.border,
                borderRadius: 6,
                cursor: 'pointer',
                flexShrink: 0,
                ...(recording ? {} : { hover: { backgroundColor: 'rgba(255, 255, 255, 0.05)' } }),
              }}
            >
              {recording ? (
                <Text style={{ fontSize: 12, color: theme.accent.primary, whiteSpace: 'nowrap' }}>
                  {t('settings.shortcuts.pressKey')}
                </Text>
              ) : (
                <Text
                  style={{
                    fontSize: 12,
                    fontFamily: 'monospace',
                    color: theme.text,
                    whiteSpace: 'nowrap',
                  }}
                >
                  {formatKeyCombo(local.hotkeys[config.action])}
                </Text>
              )}
            </div>
          </SettingsRow>
        )
      })}
      {appFooter('shortcuts')}
    </SettingsSection>
  )
}
