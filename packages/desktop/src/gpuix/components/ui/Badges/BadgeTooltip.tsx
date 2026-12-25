import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
  useWindowSize,
  type StyleDesc,
} from '@gpuix/react'
import type { Badge, Platform } from '@twirchat/shared/types'
import { useCallback, useState, type ReactNode } from 'react'

import { sanitizeDisplayText } from '../../../../views/shared/utils/display-text'
import { platformLabel } from '../../../platforms'
import { useTheme } from '../../../theme/context'
import { cancelHoverTooltip, scheduleHoverTooltip } from '../hover-tooltip-timer'
import { Text } from '../Texts/Text'

const TOOLTIP_DELAY_MS = 150
const TRIGGER_STYLE: StyleDesc = {
  display: 'flex',
  alignItems: 'center',
  flexShrink: 0,
  userSelect: 'none',
}
const TOOLTIP_STYLE: StyleDesc = { flexShrink: 0 }

function badgeSource(badge: Badge, platform?: Platform): string {
  switch (badge.type) {
    case 'seventv':
      return '7TV'
    case 'bttv':
      return 'BetterTTV'
    case 'ffz':
      return 'FrankerFaceZ'
    case 'ffzap':
      return 'FFZ:AP'
    case 'dankchat':
      return 'DankChat'
    case 'chatsen':
      return 'Chatsen'
    case 'homies':
      return 'Homies Custom'
    case 'twir':
      return 'Twir'
    default:
      return platform ? platformLabel(platform) : ''
  }
}

/** Mounted only while the tooltip is open, so chat rows hold no per-badge window subscriptions. */
function BadgeDetails({ badge, platform }: { badge: Badge; platform?: Platform }) {
  const theme = useTheme()
  const windowSize = useWindowSize()
  const title = sanitizeDisplayText(badge.text).trim() || badge.type
  const description = sanitizeDisplayText(badge.description ?? '').trim()
  const source = badgeSource(badge, platform)
  return (
    <TooltipContent
      testId={`badge-tooltip-${badge.id}`}
      role="tooltip"
      side="top"
      sideOffset={6}
      style={{
        maxWidth: Math.max(0, windowSize.width - 24),
        maxHeight: Math.max(0, Math.min(240, windowSize.height - 24)),
        overflowX: 'hidden',
        overflowY: 'scroll',
        backgroundColor: theme.popover,
        borderWidth: 1,
        borderColor: theme.border,
        borderRadius: 8,
        padding: 10,
        display: 'flex',
        flexDirection: 'column',
        gap: 4,
        boxShadow: {
          offsetX: 0,
          offsetY: 4,
          blurRadius: 16,
          spreadRadius: 0,
          color: '#00000060',
        },
      }}
    >
      <Text style={{ fontSize: 13, lineHeight: 18, fontWeight: 600, color: theme.text }}>
        {title}
      </Text>
      {source ? (
        <Text style={{ fontSize: 12, lineHeight: 16, color: theme.text2 }}>{source}</Text>
      ) : null}
      {description && description !== title ? (
        <Text style={{ fontSize: 12, lineHeight: 17, color: theme.text }}>{description}</Text>
      ) : null}
    </TooltipContent>
  )
}

export function BadgeTooltip({
  badge,
  platform,
  children,
}: {
  badge: Badge
  platform?: Platform
  children: ReactNode
}) {
  const [open, setOpen] = useState(false)
  const openNow = useCallback(() => setOpen(true), [])
  const handleEnter = useCallback(() => scheduleHoverTooltip(TOOLTIP_DELAY_MS, openNow), [openNow])
  const handleCancel = useCallback(() => cancelHoverTooltip(openNow), [openNow])
  const handleOpenChange = useCallback((next: boolean) => {
    if (!next) setOpen(false)
  }, [])

  if (!open) {
    return (
      <div
        testId={`badge-trigger-${badge.id}`}
        aria-label={badge.text || badge.type}
        tabIndex={-1}
        onMouseEnter={handleEnter}
        onMouseLeave={handleCancel}
        onMouseDown={handleCancel}
        onFocus={openNow}
        onBlur={handleCancel}
        style={TRIGGER_STYLE}
      >
        {children}
      </div>
    )
  }

  return (
    <Tooltip
      defaultOpen
      onOpenChange={handleOpenChange}
      delayDuration={0}
      disableHoverableContent
      style={TOOLTIP_STYLE}
    >
      <TooltipTrigger asChild tabIndex={-1}>
        <div
          testId={`badge-trigger-${badge.id}`}
          aria-label={badge.text || badge.type}
          style={TRIGGER_STYLE}
        >
          {children}
        </div>
      </TooltipTrigger>
      <BadgeDetails badge={badge} platform={platform} />
    </Tooltip>
  )
}
