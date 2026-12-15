import { initialsOf } from '../../../views/shared/utils/display-text'
import { useT } from '../../hooks/use-translation'
import { platformLabel } from '../../platforms'
import { platformColor } from '../../theme'
import { useTheme } from '../../theme-context'
import { StreamEditor } from '../StreamEditor'
import { PlatformIcon } from '../ui/Icon'
import { RemoteImage } from '../ui/RemoteImage'
import { Skeleton } from '../ui/Skeleton'
import { Text } from '../ui/Text'
import { DisconnectButton } from './DisconnectButton'
import type { PlatformCardProps } from './types'
import { statusDotColor, statusLabel } from './utils'

export function PlatformCard({
  platform,
  account,
  status,
  authLoading,
  onStartAuth,
  onLogout,
}: PlatformCardProps) {
  const { t } = useT()
  const theme = useTheme()
  const color = platformColor(platform)
  const isKick = platform === 'kick'
  const actionTextColor = isKick ? '#000000' : '#ffffff'

  return (
    <div
      style={{
        flexGrow: 1,
        flexBasis: 0,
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
          <PlatformIcon platform={platform} size={20} color={actionTextColor} />
        </div>

        <div style={{ flexGrow: 1, minWidth: 0, display: 'flex', flexDirection: 'column', gap: 4 }}>
          <Text
            style={{
              fontSize: 15,
              fontWeight: 700,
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
              {statusLabel(status, t)}
            </Text>
          </div>
        </div>
      </div>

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
        {account ? (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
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

              <div style={{ display: 'flex', flexDirection: 'column', gap: 2, minWidth: 0 }}>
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
            </div>

            <div style={{ alignSelf: 'flex-start' }}>
              <DisconnectButton onClick={onLogout} />
            </div>
          </div>
        ) : (
          <div
            testId={`connect-${platform}`}
            onClick={authLoading ? undefined : onStartAuth}
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              justifyContent: 'center',
              gap: 6,
              backgroundColor: color,
              borderRadius: 8,
              paddingTop: 9,
              paddingBottom: 9,
              paddingLeft: 14,
              paddingRight: 14,
              cursor: authLoading ? 'not-allowed' : 'pointer',
              opacity: authLoading ? 0.45 : 1,
              hover: authLoading ? undefined : { opacity: 0.88 },
            }}
          >
            <Text
              style={{
                fontSize: 13,
                fontWeight: 600,
                color: actionTextColor,
                whiteSpace: 'nowrap',
              }}
            >
              {authLoading ? t('app.platforms.opening') : t('app.platforms.connect')}
            </Text>
          </div>
        )}

        {account && (platform === 'twitch' || platform === 'kick') ? (
          <div
            style={{
              marginTop: 2,
              borderTopWidth: 1,
              borderColor: theme.border,
              paddingTop: 14,
            }}
          >
            <StreamEditor platform={platform} channelId={account.platformUserId} />
          </div>
        ) : status?.status === 'connecting' ? (
          <Skeleton variant="card" height={100} />
        ) : null}
      </div>
    </div>
  )
}
