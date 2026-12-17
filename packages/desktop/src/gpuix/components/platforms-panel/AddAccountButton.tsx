import type { StyleDesc } from '@gpuix/react'
import type { Platform } from '@twirchat/shared/types'
import { useRef, useState } from 'react'

import { useT } from '../../hooks/use-translation'
import { useOverlayClose } from '../../state/overlays'
import { useTheme } from '../../theme-context'
import { Icon } from '../ui/Icons/Icon'
import { Text } from '../ui/Texts/Text'

interface AddAccountButtonProps {
  platform: Platform
  disabled: boolean
  onOpen: () => void
  onCopyLink: () => void
}

export function AddAccountButton({
  platform,
  disabled,
  onOpen,
  onCopyLink,
}: AddAccountButtonProps) {
  const { t } = useT()
  const theme = useTheme()
  const [open, setOpen] = useState(false)
  // The mousedown that dismisses the menu ends in a click on the arrow; ignore that click.
  const dismissedAt = useRef(0)
  useOverlayClose(open, () => setOpen(false))

  function choose(action: () => void) {
    setOpen(false)
    action()
  }

  const segment: StyleDesc = {
    paddingTop: 9,
    paddingBottom: 9,
    cursor: disabled ? 'default' : 'pointer',
    hover: disabled ? {} : { backgroundColor: theme.fillHover },
  }

  function item(label: string, detail: string, action: () => void, testId: string) {
    return (
      <div
        role="menuitem"
        testId={testId}
        tabIndex={0}
        autoFocus={testId.endsWith('-open')}
        onClick={() => choose(action)}
        onKeyDown={(event) => {
          if (event.key === 'enter' || event.key === 'space') {
            event.preventDefault()
            choose(action)
          }
        }}
        style={{
          display: 'flex',
          flexDirection: 'column',
          gap: 2,
          paddingTop: 6,
          paddingBottom: 6,
          paddingLeft: 8,
          paddingRight: 8,
          borderRadius: 4,
          cursor: 'pointer',
          hover: { backgroundColor: theme.fillHover },
        }}
      >
        <Text style={{ fontSize: 12, color: theme.text }}>{label}</Text>
        <Text style={{ fontSize: 11, color: theme.text2 }}>{detail}</Text>
      </div>
    )
  }

  return (
    <div style={{ position: 'relative', display: 'flex', flexShrink: 0, width: '100%' }}>
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          width: '100%',
          borderRadius: 8,
          borderWidth: 1,
          borderColor: theme.border,
          backgroundColor: theme.fill,
          overflow: 'hidden',
          opacity: disabled ? 0.45 : 1,
        }}
      >
        <div
          testId={`add-account-${platform}`}
          tabIndex={disabled ? undefined : 0}
          onClick={() => {
            if (!disabled) onOpen()
          }}
          onKeyDown={(event) => {
            if (!disabled && (event.key === 'enter' || event.key === 'space')) {
              event.preventDefault()
              onOpen()
            }
          }}
          style={{
            ...segment,
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            justifyContent: 'center',
            gap: 8,
            flexGrow: 1,
            paddingLeft: 14,
            paddingRight: 14,
            borderTopLeftRadius: 7,
            borderBottomLeftRadius: 7,
          }}
        >
          <Icon name="plus" size={14} color={theme.text} />
          <Text style={{ fontSize: 13, fontWeight: 600, color: theme.text }}>
            {t('app.accounts.add')}
          </Text>
        </div>

        <div
          testId={`add-account-${platform}-more`}
          role="button"
          aria-label={t('app.accounts.moreWays')}
          tabIndex={disabled ? undefined : 0}
          onClick={() => {
            if (disabled || Date.now() - dismissedAt.current < 250) return
            setOpen((value) => !value)
          }}
          onKeyDown={(event) => {
            if (!disabled && (event.key === 'enter' || event.key === 'space')) {
              event.preventDefault()
              setOpen((value) => !value)
            }
          }}
          style={{
            ...segment,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            paddingLeft: 10,
            paddingRight: 10,
            borderLeftWidth: 1,
            borderColor: theme.border,
            borderTopRightRadius: 7,
            borderBottomRightRadius: 7,
            flexShrink: 0,
          }}
        >
          <Icon name="chevronDown" size={12} color={theme.text2} />
        </div>
      </div>

      {open && !disabled ? (
        <anchored deferred side="bottom" align="end" gap={4}>
          <div
            role="menu"
            testId={`add-account-${platform}-menu`}
            onMouseDownOutside={() => {
              dismissedAt.current = Date.now()
              setOpen(false)
            }}
            style={{
              display: 'flex',
              flexDirection: 'column',
              minWidth: 240,
              padding: 4,
              backgroundColor: theme.popover,
              borderWidth: 1,
              borderColor: theme.border,
              borderRadius: 7,
              overflow: 'hidden',
            }}
          >
            {item(
              t('app.accounts.openInBrowser'),
              t('app.accounts.openInBrowserDetail'),
              onOpen,
              `add-account-${platform}-open`,
            )}
            {item(
              t('app.accounts.copyLink'),
              t('app.accounts.copyLinkDetail'),
              onCopyLink,
              `add-account-${platform}-copy`,
            )}
          </div>
        </anchored>
      ) : null}
    </div>
  )
}
