import { Tooltip, TooltipContent, TooltipTrigger, type StyleDesc } from '@gpuix/react'
import type { Account, Platform } from '@twirchat/shared/types'
import { useRef, useState } from 'react'

import { initialsOf } from '../../../views/shared/utils/display-text'
import { useT } from '../../hooks/use-translation'
import { platformLabel } from '../../platforms'
import { useOverlayClose } from '../../state/overlays'
import { platformColor } from '../../theme'
import { useTheme } from '../../theme-context'
import { Icon, PlatformIcon } from '../ui/Icons/Icon'
import { RemoteImage } from '../ui/Images/RemoteImage'
import { Text } from '../ui/Texts/Text'
import type { SavedPlatformRowProps } from './types'

function SavedPlatformIdentity({
  platform,
  activeAccount,
  accountsCount,
}: {
  platform: Platform
  activeAccount?: Account
  accountsCount: number
}) {
  const { t } = useT()
  const theme = useTheme()
  const color = platformColor(platform)

  return (
    <div
      style={{
        width: 180,
        flexShrink: 0,
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'flex-start',
        gap: 12,
      }}
    >
      <div
        style={{
          width: 40,
          height: 40,
          borderRadius: 10,
          backgroundColor: color,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          flexShrink: 0,
        }}
      >
        <PlatformIcon
          platform={platform}
          size={20}
          color={platform === 'kick' ? '#000000' : '#ffffff'}
        />
      </div>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 2, minWidth: 0 }}>
        <Text style={{ fontSize: 13, fontWeight: 700, color: theme.text }}>
          {platformLabel(platform)}
        </Text>
        <Text style={{ fontSize: 11, color: theme.text2 }}>
          {accountsCount === 0
            ? t('app.accounts.savedCount', { count: '0' })
            : activeAccount
              ? `@${activeAccount.username}`
              : t('app.accounts.savedCount', { count: String(accountsCount) })}
        </Text>
      </div>
    </div>
  )
}

function AccountMenu({
  busy,
  isActive,
  onForget,
  onUseAnonymously,
}: {
  busy: boolean
  isActive: boolean
  onForget: () => void
  onUseAnonymously: () => void
}) {
  const { t } = useT()
  const theme = useTheme()
  const [open, setOpen] = useState(false)
  const dismissedAt = useRef(0)
  useOverlayClose(open, () => setOpen(false))

  function choose(action: () => void) {
    setOpen(false)
    action()
  }

  const itemStyle: StyleDesc = {
    display: 'flex',
    flexDirection: 'row',
    alignItems: 'center',
    paddingTop: 8,
    paddingBottom: 8,
    paddingLeft: 10,
    paddingRight: 10,
    borderRadius: 4,
    cursor: 'pointer',
    hover: { backgroundColor: theme.fillHover },
  }

  return (
    <div style={{ position: 'relative', display: 'flex', flexShrink: 0 }}>
      <div
        role="button"
        tabIndex={busy ? undefined : 0}
        onClick={() => {
          if (busy || Date.now() - dismissedAt.current < 250) return
          setOpen((value) => !value)
        }}
        onKeyDown={(event) => {
          if (!busy && (event.key === 'enter' || event.key === 'space')) {
            event.preventDefault()
            setOpen((value) => !value)
          }
        }}
        style={{
          width: 28,
          height: 28,
          borderRadius: 6,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          cursor: busy ? 'default' : 'pointer',
          opacity: busy ? 0.45 : 1,
          hover: busy ? {} : { backgroundColor: theme.fillHover },
        }}
      >
        <Icon name="moreVertical" size={16} color={theme.text2} />
      </div>

      {open && !busy ? (
        <anchored deferred side="bottom" align="end" gap={4}>
          <div
            role="menu"
            onMouseDownOutside={() => {
              dismissedAt.current = Date.now()
              setOpen(false)
            }}
            style={{
              display: 'flex',
              flexDirection: 'column',
              minWidth: 180,
              padding: 4,
              backgroundColor: theme.popover,
              borderWidth: 1,
              borderColor: theme.border,
              borderRadius: 7,
              overflow: 'hidden',
            }}
          >
            <div
              role="menuitem"
              tabIndex={isActive ? 0 : undefined}
              onClick={() => {
                if (isActive) choose(onUseAnonymously)
              }}
              onKeyDown={(event) => {
                if (isActive && (event.key === 'enter' || event.key === 'space')) {
                  event.preventDefault()
                  choose(onUseAnonymously)
                }
              }}
              style={{
                ...itemStyle,
                opacity: isActive ? 1 : 0.45,
                cursor: isActive ? 'pointer' : 'default',
              }}
            >
              <Text style={{ fontSize: 12, color: theme.text }}>
                {t('app.accounts.useAnonymously')}
              </Text>
            </div>
            <div
              role="menuitem"
              tabIndex={0}
              onClick={() => choose(onForget)}
              onKeyDown={(event) => {
                if (event.key === 'enter' || event.key === 'space') {
                  event.preventDefault()
                  choose(onForget)
                }
              }}
              style={itemStyle}
            >
              <Text style={{ fontSize: 12, color: '#ef4444' }}>{t('app.accounts.forget')}</Text>
            </div>
          </div>
        </anchored>
      ) : null}
    </div>
  )
}

function SavedAccountItem({
  account,
  isActive,
  isAnonymousMode,
  busy,
  onActivate,
  onForget,
  onUseAnonymously,
}: {
  account: Account
  isActive: boolean
  isAnonymousMode: boolean
  busy: boolean
  onActivate: () => void
  onForget: () => void
  onUseAnonymously: () => void
}) {
  const { t } = useT()
  const theme = useTheme()

  const canActivate = !busy && !isActive

  function activateOnKeyDown(event: { key?: string; preventDefault(): void }) {
    if (canActivate && (event.key === 'enter' || event.key === 'space')) {
      event.preventDefault()
      onActivate()
    }
  }

  const accountBlock = (
    <div
      role={canActivate ? 'button' : undefined}
      tabIndex={canActivate ? 0 : undefined}
      onClick={canActivate ? onActivate : undefined}
      onKeyDown={activateOnKeyDown}
      style={{
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'center',
        gap: 10,
        minWidth: 0,
        flexGrow: 1,
        paddingTop: 6,
        paddingBottom: 6,
        paddingLeft: 6,
        paddingRight: 6,
        borderRadius: 8,
        cursor: canActivate ? 'pointer' : 'default',
        hover: isAnonymousMode ? { backgroundColor: theme.fillHover } : {},
      }}
    >
      <div
        style={{
          width: 34,
          height: 34,
          borderRadius: 17,
          overflow: 'hidden',
          flexShrink: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          backgroundColor: theme.fill,
        }}
      >
        {account.avatarUrl ? (
          <RemoteImage
            url={account.avatarUrl}
            thumbnailSize={32}
            objectFit="cover"
            style={{ width: '100%', height: '100%', borderRadius: 17 }}
          />
        ) : (
          <Text style={{ fontSize: 13, fontWeight: 700, color: theme.text2 }}>
            {initialsOf(account.displayName)}
          </Text>
        )}
      </div>

      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          gap: 4,
          minWidth: 0,
          flexGrow: 1,
        }}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 8,
            minWidth: 0,
            flexWrap: 'wrap',
          }}
        >
          <Text
            style={{
              fontSize: 13,
              fontWeight: 600,
              color: theme.text,
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
          >
            {account.displayName}
          </Text>
          <Text
            style={{
              fontSize: 12,
              color: theme.text2,
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
          >
            {`@${account.username}`}
          </Text>
          {isActive ? (
            <div
              style={{
                paddingTop: 2,
                paddingBottom: 2,
                paddingLeft: 8,
                paddingRight: 8,
                borderRadius: 999,
                backgroundColor: 'rgba(34, 197, 94, 0.12)',
                borderWidth: 1,
                borderColor: 'rgba(34, 197, 94, 0.28)',
                flexShrink: 0,
              }}
            >
              <Text style={{ fontSize: 10, fontWeight: 700, color: '#22c55e' }}>
                {t('app.accounts.active')}
              </Text>
            </div>
          ) : isAnonymousMode ? (
            <div
              style={{
                paddingTop: 2,
                paddingBottom: 2,
                paddingLeft: 8,
                paddingRight: 8,
                borderRadius: 999,
                backgroundColor: theme.fill,
                borderWidth: 1,
                borderColor: theme.border,
                flexShrink: 0,
              }}
            >
              <Text style={{ fontSize: 10, fontWeight: 700, color: theme.text2 }}>
                {t('app.accounts.anonymous')}
              </Text>
            </div>
          ) : null}
        </div>
      </div>
    </div>
  )

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'center',
        gap: 10,
        paddingTop: 2,
        paddingBottom: 10,
        paddingLeft: 4,
        paddingRight: 4,
        minWidth: 0,
      }}
    >
      <div style={{ display: 'flex', flexGrow: 1, minWidth: 0 }}>
        {isAnonymousMode ? (
          <Tooltip delayDuration={200}>
            <TooltipTrigger asChild>{accountBlock}</TooltipTrigger>
            <TooltipContent
              side="top"
              align="start"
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
                {t('app.accounts.anonymousTooltip')}
              </Text>
            </TooltipContent>
          </Tooltip>
        ) : (
          accountBlock
        )}
      </div>

      <AccountMenu
        busy={busy}
        isActive={isActive}
        onForget={onForget}
        onUseAnonymously={onUseAnonymously}
      />
    </div>
  )
}

function SavedPlatformAccounts({
  platform,
  activeAccount,
  accounts,
  busy,
  onUseAnonymously,
  onActivate,
  onForget,
}: SavedPlatformRowProps) {
  const { t } = useT()
  const theme = useTheme()

  return (
    <div
      style={{
        flexGrow: 1,
        flexBasis: 320,
        minWidth: 0,
        display: 'flex',
        flexDirection: 'column',
        gap: 2,
      }}
    >
      {accounts.map((account) => {
        const isActive = activeAccount?.id === account.id

        return (
          <SavedAccountItem
            key={account.id}
            account={account}
            isActive={isActive}
            isAnonymousMode={!activeAccount}
            busy={busy}
            onActivate={() => onActivate(account.id)}
            onForget={() => onForget(account.id)}
            onUseAnonymously={onUseAnonymously}
          />
        )
      })}

      {!accounts.length ? (
        <Text style={{ fontSize: 12, color: theme.text2, paddingTop: 8, paddingBottom: 8 }}>
          {t('app.accounts.none', { platform: platformLabel(platform) })}
        </Text>
      ) : null}
    </div>
  )
}

export function SavedPlatformRow(props: SavedPlatformRowProps) {
  const { platform, activeAccount } = props

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'row',
        flexWrap: 'wrap',
        alignItems: 'flex-start',
        gap: 16,
        paddingTop: 14,
        paddingBottom: 14,
        paddingLeft: 8,
      }}
    >
      <SavedPlatformIdentity
        platform={platform}
        activeAccount={activeAccount}
        accountsCount={props.accounts.length}
      />
      <SavedPlatformAccounts {...props} />
    </div>
  )
}
