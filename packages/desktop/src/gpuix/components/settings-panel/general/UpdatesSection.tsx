import { Tooltip, TooltipContent, TooltipTrigger } from '@gpuix/react'

import { useT } from '../../../hooks/use-translation'
import { useTheme } from '../../../theme/context'
import { SettingsRow, SettingsSection } from '../../settings/SettingsLayout'
import { Switch } from '../../ui/Forms/Switch'
import { Icon } from '../../ui/Icons/Icon'
import { Text } from '../../ui/Texts/Text'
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
        inlineControl
        label={t('settings.updates.version')}
        hint={t('settings.updates.versionHint')}
      >
        <Tooltip delayDuration={200}>
          <TooltipTrigger asChild>
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                paddingTop: 4,
                paddingBottom: 4,
                paddingLeft: 10,
                paddingRight: 10,
                marginRight: 6,
                borderRadius: 999,
                backgroundColor: theme.fill,
                borderWidth: 1,
                borderColor: theme.border,
              }}
            >
              <Text style={{ fontSize: 12, fontWeight: 600, color: theme.text2 }}>
                {appVersion}
              </Text>
            </div>
          </TooltipTrigger>
          <TooltipContent
            side="top"
            align="center"
            style={{
              backgroundColor: theme.popover,
              borderWidth: 1,
              borderColor: theme.border,
              borderRadius: 6,
              paddingTop: 4,
              paddingBottom: 4,
              paddingLeft: 8,
              paddingRight: 8,
            }}
          >
            <Text style={{ fontSize: 11, color: theme.text }}>{t('settings.updates.version')}</Text>
          </TooltipContent>
        </Tooltip>
      </SettingsRow>
      <SettingsRow
        inlineControl
        label={t('settings.updates.checkNow')}
        hint={t('settings.updates.checkNowHint')}
      >
        <Tooltip delayDuration={200}>
          <TooltipTrigger asChild>
            <div
              testId="updates-check-button"
              role="button"
              aria-label={t('settings.updates.check')}
              onClick={checkingUpdates ? undefined : onCheckUpdates}
              style={{
                width: 32,
                height: 32,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                marginRight: 6,
                borderRadius: 8,
                borderWidth: 1,
                borderColor: theme.border,
                backgroundColor: theme.surface2,
                opacity: checkingUpdates ? 0.6 : 1,
                cursor: checkingUpdates ? 'default' : 'pointer',
                hover: checkingUpdates ? undefined : { backgroundColor: theme.fillHover },
              }}
            >
              <Icon name="refresh" size={16} color={theme.text} />
            </div>
          </TooltipTrigger>
          <TooltipContent
            side="top"
            align="center"
            style={{
              backgroundColor: theme.popover,
              borderWidth: 1,
              borderColor: theme.border,
              borderRadius: 6,
              paddingTop: 4,
              paddingBottom: 4,
              paddingLeft: 8,
              paddingRight: 8,
            }}
          >
            <Text style={{ fontSize: 11, color: theme.text }}>
              {checkingUpdates ? t('settings.updates.checking') : t('settings.updates.check')}
            </Text>
          </TooltipContent>
        </Tooltip>
      </SettingsRow>
      <SettingsRow
        last
        inlineControl
        label={t('settings.updates.auto')}
        hint={t('settings.updates.autoHint')}
      >
        <Tooltip delayDuration={200}>
          <TooltipTrigger asChild>
            <div style={{ display: 'flex', paddingRight: 6 }}>
              <Switch
                checked={local.autoCheckUpdates ?? false}
                onChange={(value) =>
                  patch((draft) => {
                    draft.autoCheckUpdates = value
                  })
                }
              />
            </div>
          </TooltipTrigger>
          <TooltipContent
            side="top"
            align="center"
            style={{
              backgroundColor: theme.popover,
              borderWidth: 1,
              borderColor: theme.border,
              borderRadius: 6,
              paddingTop: 4,
              paddingBottom: 4,
              paddingLeft: 8,
              paddingRight: 8,
            }}
          >
            <Text style={{ fontSize: 11, color: theme.text }}>{t('settings.updates.auto')}</Text>
          </TooltipContent>
        </Tooltip>
      </SettingsRow>
      {appFooter('updates')}
    </SettingsSection>
  )
}
