import { useState } from 'react'

import { initialsOf } from '../../../views/shared/utils/display-text'
import { useT } from '../../hooks/use-translation'
import { platformLabel } from '../../platforms'
import { platformColor } from '../../theme'
import { useTheme } from '../../theme-context'
import { StreamEditor } from '../StreamEditor'
import { Icon, PlatformIcon } from '../ui/Icons/Icon'
import { RemoteImage } from '../ui/Images/RemoteImage'
import { Skeleton } from '../ui/Skeletons/Skeleton'
import { Text } from '../ui/Texts/Text'
import { AddAccountButton } from './AddAccountButton'
import { DisconnectButton } from './DisconnectButton'
import type { PlatformCardProps } from './types'
import { statusDotColor, statusLabel } from './utils'

export function PlatformCard({
  platform,
  account,
  savedAccounts,
  status,
  authLoading,
  onStartAuth,
  onCopyAuthLink,
  onLogout,
  onActivateAccount,
}: PlatformCardProps) {
  const { t } = useT()
  const theme = useTheme()
  const [expanded, setExpanded] = useState(true)
  const color = platformColor(platform)
  const savedCount = savedAccounts.length
  const hasAccounts = Boolean(account) || savedCount > 0
  const canToggle = hasAccounts
  const statusText = account
    ? status?.status === 'connected' && savedCount > 1
      ? t('app.platforms.status.connectedCount', { count: String(savedCount) })
      : statusLabel(status, t)
    : status?.status === 'error' || status?.status === 'connecting'
      ? statusLabel(status, t)
      : savedCount > 0
        ? t('app.accounts.savedCount', { count: savedCount })
        : statusLabel(status, t)
  const firstSavedAccount = savedAccounts[0]

  const accountRow = account ? (
    <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 10 }}>
      <div
        style={{
          width: 36,
          height: 36,
          borderRadius: 18,
          borderWidth: 2,
          borderColor: color,
          overflow: 'hidden',
          flexShrink: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          backgroundColor: color,
        }}
      >
        {account.avatarUrl ? (
          <RemoteImage
            url={account.avatarUrl}
            thumbnailSize={32}
            objectFit="cover"
            style={{ width: '100%', height: '100%', borderRadius: 16 }}
          />
        ) : (
          <Text style={{ fontSize: 15, fontWeight: 700, color: '#ffffff' }}>
            {initialsOf(account.displayName)}
          </Text>
        )}
      </div>

      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          gap: 2,
          minWidth: 0,
          flexGrow: 1,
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
            fontSize: 11,
            color: theme.text2,
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
          }}
        >
          {`@${account.username}`}
        </Text>
      </div>

      <DisconnectButton onClick={onLogout} />
    </div>
  ) : (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        justifyContent: 'center',
        gap: 8,
        paddingTop: 8,
        paddingBottom: 8,
      }}
    >
      <Icon name="users" size={24} color={theme.text2} />
      <Text style={{ fontSize: 13, color: theme.text2, textAlign: 'center' }}>
        {t('app.accounts.anonymous')}
      </Text>
    </div>
  )

  const addAccountBody = (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        gap: 14,
        paddingTop: 16,
        paddingBottom: 16,
        paddingLeft: 16,
        paddingRight: 16,
        flexGrow: 1,
      }}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          justifyContent: 'center',
          gap: 10,
          flexGrow: 1,
          paddingTop: 8,
          paddingBottom: 8,
        }}
      >
        <Icon name="link" size={28} color={theme.text2} />
        <Text
          style={{
            fontSize: 12,
            color: theme.text2,
            whiteSpace: 'normal',
            textAlign: 'center',
          }}
        >
          {hasAccounts ? t('app.platforms.addAnotherHint') : t('app.platforms.connectHint')}
        </Text>
      </div>
      {!account && status?.status === 'connecting' ? (
        <Skeleton variant="card" height={100} />
      ) : null}
      <AddAccountButton
        platform={platform}
        disabled={authLoading}
        onOpen={onStartAuth}
        onCopyLink={onCopyAuthLink}
      />
    </div>
  )

  const mainBody = (
    <>
      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          gap: 14,
          paddingTop: 16,
          paddingBottom: 16,
          paddingLeft: 16,
          paddingRight: 16,
          flexGrow: !account && firstSavedAccount ? 1 : 0,
        }}
      >
        {accountRow}
        {!account && status?.status === 'connecting' ? (
          <Skeleton variant="card" height={100} />
        ) : null}
      </div>

      {!account && firstSavedAccount ? (
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            paddingLeft: 16,
            paddingRight: 16,
            paddingBottom: 16,
          }}
        >
          <div
            testId={`platform-activate-first-${platform}`}
            onClick={() => onActivateAccount(firstSavedAccount.id)}
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              justifyContent: 'center',
              flexGrow: 1,
              paddingTop: 9,
              paddingBottom: 9,
              paddingLeft: 14,
              paddingRight: 14,
              borderRadius: 8,
              borderWidth: 1,
              borderColor: theme.border,
              backgroundColor: theme.fill,
              cursor: 'pointer',
              hover: { backgroundColor: theme.fillHover },
            }}
          >
            <Text style={{ fontSize: 13, fontWeight: 600, color: theme.text }}>
              {t('app.accounts.useFirstAdded')}
            </Text>
          </div>
        </div>
      ) : null}

      {account && (platform === 'twitch' || platform === 'kick') ? (
        <>
          <div style={{ height: 1, backgroundColor: theme.border, flexShrink: 0 }} />
          <StreamEditor platform={platform} channelId={account.platformUserId} />
        </>
      ) : null}
    </>
  )

  return (
    <div
      style={{
        flexGrow: 1,
        flexBasis: 260,
        minWidth: 0,
        backgroundColor: theme.surface,
        borderWidth: 1,
        borderColor: theme.border,
        borderRadius: 14,
        overflow: 'hidden',
        display: 'flex',
        flexDirection: 'column',
      }}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          gap: 12,
          paddingTop: 16,
          paddingBottom: 16,
          paddingLeft: 16,
          paddingRight: 16,
          borderBottomWidth: 1,
          borderColor: theme.border,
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

        <div style={{ flexGrow: 1, minWidth: 0, display: 'flex', flexDirection: 'column', gap: 4 }}>
          <Text
            style={{
              fontSize: 15,
              fontWeight: 800,
              color: theme.text,
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
          >
            {platformLabel(platform)}
          </Text>
          <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 6 }}>
            <div
              style={{
                width: 7,
                height: 7,
                borderRadius: 4,
                flexShrink: 0,
                backgroundColor: statusDotColor(status),
                boxShadow:
                  status?.status === 'connected'
                    ? {
                        offsetX: 0,
                        offsetY: 0,
                        blurRadius: 6,
                        spreadRadius: 0,
                        color: 'rgba(34, 197, 94, 0.6)',
                      }
                    : undefined,
              }}
            />
            <Text
              style={{
                fontSize: 12,
                color: theme.text2,
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
            >
              {statusText}
            </Text>
          </div>
        </div>

        {canToggle ? (
          <div
            testId={`platform-card-toggle-${platform}`}
            onClick={() => setExpanded((value) => !value)}
            style={{
              width: 28,
              height: 28,
              borderRadius: 8,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              cursor: 'pointer',
              flexShrink: 0,
              hover: { backgroundColor: theme.fill },
            }}
          >
            <Icon name={expanded ? 'chevronDown' : 'chevronRight'} size={16} color={theme.text2} />
          </div>
        ) : null}
      </div>

      <div style={{ display: 'flex', flexDirection: 'column', flexGrow: 1 }}>
        {hasAccounts ? (expanded ? mainBody : addAccountBody) : addAccountBody}
      </div>
    </div>
  )
}
