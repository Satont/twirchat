import type { NormalizedChatMessage, TimestampFormat } from '@twirchat/shared/types'
import type { ReactNode } from 'react'

import { useT } from '../hooks/use-translation'
import { twitchActivitiesStore } from '../state/twitch-activities'
import { useStoreSelector } from '../state/use-store'
import { useTheme } from '../theme-context'
import { TwitchChatNotice } from './TwitchChatNotice'
import { Icon } from './ui/Icon'
import { RemoteImage } from './ui/RemoteImage'
import { ChatText } from './ui/Text'

interface TwitchRewardNoticeProps {
  message: NormalizedChatMessage
  rewardId: string
  channelSlug?: string
  fontSize: number
  authorName?: string
  time?: string
  chatTheme?: 'modern' | 'compact'
  timestampFormat?: TimestampFormat
  sourceLabel?: ReactNode
  children?: ReactNode
}

export function TwitchRewardNotice({
  message,
  rewardId,
  channelSlug,
  fontSize,
  authorName,
  time,
  chatTheme,
  timestampFormat,
  sourceLabel,
  children,
}: TwitchRewardNoticeProps) {
  const theme = useTheme()
  const { language, tPlural } = useT()
  const title = message.metadata?.rewardTitle
  const cost = message.metadata?.rewardCost
  const sourceId = message.metadata?.sharedChat?.sourceChannelId
  const unlockedEmote = !children && message.type === 'system' ? message.emotes[0] : undefined
  const channel = (channelSlug ?? message.channelId).toLowerCase()
  const reward = useStoreSelector(twitchActivitiesStore, (activities) => {
    if (title && cost !== undefined) return undefined
    if (sourceId) {
      for (const { snapshot } of activities.values()) {
        if (snapshot?.channelId === sourceId)
          return snapshot.rewards.find((entry) => entry.id === rewardId)
      }
      return undefined
    }
    return activities.get(channel)?.snapshot?.rewards.find((entry) => entry.id === rewardId)
  })
  const points = cost ?? reward?.cost
  const summary = [
    authorName,
    title || reward?.title,
    points === undefined
      ? undefined
      : tPlural('activities.rewards.points', points, { count: points.toLocaleString(language) }),
  ]
    .filter(Boolean)
    .join(' · ')

  return (
    <TwitchChatNotice
      id={message.id}
      kind="reward_redemption"
      fontSize={fontSize}
      summary={summary}
      time={time}
      chatTheme={chatTheme}
      timestampFormat={timestampFormat}
      sourceLabel={sourceLabel}
    >
      {children ??
        (unlockedEmote ? (
          <div
            testId={`twitch-reward-unlocked-emote-${unlockedEmote.name}`}
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              gap: 6,
              paddingTop: 2,
            }}
          >
            <RemoteImage
              url={unlockedEmote.imageUrl}
              objectFit="contain"
              style={{
                width: Math.max(22, fontSize + 8),
                height: Math.max(22, fontSize + 8),
                flexShrink: 0,
              }}
              fallback={<Icon name="smile" size={Math.max(16, fontSize)} color={theme.link} />}
            />
            <ChatText style={{ fontSize, fontWeight: 600, color: theme.text }}>
              {unlockedEmote.name}
            </ChatText>
          </div>
        ) : null)}
    </TwitchChatNotice>
  )
}
