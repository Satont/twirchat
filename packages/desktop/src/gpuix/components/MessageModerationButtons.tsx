import { Tooltip, TooltipContent, TooltipTrigger } from '@gpuix/react'
import {
  isModerationButtonSupportedOnPlatform,
  type ModerationButtonConfig,
} from '@twirchat/shared/moderation-buttons'
import { memo } from 'react'

import type { ModerationPlatform } from '../../services/moderation/types'
import { useLanguage } from '../hooks/use-translation'
import { claimMessageRowClick } from '../message-row-click'
import {
  moderationButtonAccentColor,
  moderationButtonIcon,
  moderationButtonTooltip,
  toChatModerationAction,
  type ChatModerationAction,
} from '../moderation-buttons'
import { withAlpha } from '../theme'
import { useTheme } from '../theme-context'
import { Icon } from './ui/Icons/Icon'
import { Text } from './ui/Texts/Text'

interface MessageModerationButtonsProps {
  buttons: readonly ModerationButtonConfig[]
  platform: ModerationPlatform
  fontSize: number
  messageId: string
  messageDeleted?: boolean
  disabled?: boolean
  marginRight?: number
  onModerate?: (action: ChatModerationAction) => void
}

function buttonBoxHeight(fontSize: number): number {
  return Math.max(16, Math.round(fontSize * 1.2))
}

function buttonIconSize(fontSize: number): number {
  return Math.max(11, Math.round(fontSize * 0.9))
}

function buttonLabelFontSize(fontSize: number): number {
  return Math.max(9, Math.round(fontSize * 0.72))
}

export const MessageModerationButtons = memo(function MessageModerationButtons({
  buttons,
  platform,
  fontSize,
  messageId,
  messageDeleted = false,
  disabled = false,
  marginRight = 0,
  onModerate,
}: MessageModerationButtonsProps) {
  const theme = useTheme()
  useLanguage()
  const visibleButtons = buttons.filter(
    (button) => button.enabled && isModerationButtonSupportedOnPlatform(button, platform),
  )
  if (visibleButtons.length === 0) return null

  const boxHeight = buttonBoxHeight(fontSize)
  const iconSize = buttonIconSize(fontSize)
  const labelSize = buttonLabelFontSize(fontSize)

  return (
    <div
      testId={`chat-mod-buttons-${messageId}`}
      style={{
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'center',
        gap: 2,
        flexShrink: 0,
        userSelect: 'none',
        ...(marginRight ? { marginRight } : {}),
      }}
    >
      {visibleButtons.map((button) => {
        const isDisabled = disabled || (button.action === 'delete_message' && messageDeleted)
        const accent = moderationButtonAccentColor(button.action)
        const tooltip = moderationButtonTooltip(button)
        const label = button.label?.trim() ?? ''
        const hasLabel = label.length > 0

        const trigger = (
          <div
            testId={`chat-mod-btn-${messageId}-${button.id}`}
            role="button"
            aria-label={tooltip}
            onClick={(event) => {
              if (!claimMessageRowClick(event)) return
              if (isDisabled || !onModerate) return
              onModerate(toChatModerationAction(button))
            }}
            style={{
              height: boxHeight,
              minWidth: boxHeight,
              ...(hasLabel
                ? {
                    paddingLeft: 4,
                    paddingRight: 4,
                    borderWidth: 1,
                    borderColor: withAlpha(theme.text2, 0.28),
                    backgroundColor: withAlpha(theme.text2, 0.08),
                  }
                : {
                    width: boxHeight,
                    backgroundColor: 'transparent',
                  }),
              borderRadius: 4,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              flexShrink: 0,
              cursor: isDisabled || !onModerate ? 'default' : 'pointer',
              opacity: isDisabled ? 0.35 : 1,
              ...(isDisabled || !onModerate
                ? {}
                : {
                    hover: hasLabel
                      ? {
                          backgroundColor: withAlpha(accent, 0.22),
                          borderColor: withAlpha(accent, 0.6),
                        }
                      : {
                          backgroundColor: withAlpha(accent, 0.2),
                        },
                  }),
            }}
          >
            {hasLabel ? (
              <Text
                style={{
                  fontSize: labelSize,
                  fontWeight: 600,
                  lineHeight: Math.max(10, boxHeight - 4),
                  color: theme.text2,
                  whiteSpace: 'nowrap',
                  pointerEvents: 'none',
                }}
              >
                {label}
              </Text>
            ) : (
              <Icon
                name={moderationButtonIcon(button.action)}
                size={iconSize}
                color={theme.text2}
              />
            )}
          </div>
        )

        return (
          <Tooltip
            key={button.id}
            delayDuration={300}
            disableHoverableContent
            style={{ flexShrink: 0 }}
          >
            <TooltipTrigger asChild tabIndex={-1}>
              {trigger}
            </TooltipTrigger>
            <TooltipContent
              side="top"
              sideOffset={5}
              style={{
                backgroundColor: theme.popover,
                borderWidth: 1,
                borderColor: theme.border,
                borderRadius: 6,
                paddingTop: 5,
                paddingBottom: 5,
                paddingLeft: 8,
                paddingRight: 8,
              }}
            >
              <Text style={{ fontSize: 11, color: theme.text, whiteSpace: 'nowrap' }}>
                {tooltip}
              </Text>
            </TooltipContent>
          </Tooltip>
        )
      })}
    </div>
  )
})
