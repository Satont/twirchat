import { useGpuixRequired, type PublicInstance } from '@gpuix/react'
import { memo, useEffect, useMemo, useRef, useState } from 'react'

import { useBackend } from '../../backend-context'
import { useT } from '../../hooks/use-translation'
import { showNotice } from '../../state/app'
import { channelRoomStore, roomKey } from '../../state/channel-state'
import { runTwitchActivity, twitchActivitiesStore } from '../../state/twitch-activities'
import { useStoreSelector } from '../../state/use-store'
import { useTheme } from '../../theme/context'
import { isRewardVisibleToViewer, rewardDisplayTitle } from '../twitch-activities/rewards-helpers'
import { Icon } from '../ui/Icons/Icon'
import { RemoteImage } from '../ui/Images/RemoteImage'
import { Text } from '../ui/Texts/Text'
import { EMPTY_EMOTES, EMPTY_REWARDS } from './consts'
import { RewardsPopup } from './RewardsPopup'
import type { ChannelPointsControlProps, EmoteSelection, Redemption } from './types'

export const ChannelPointsControl = memo(function ChannelPointsControl({
  accountId,
  channelSlug,
  isBroadcaster = false,
  open,
  onOpen,
  onClose,
}: ChannelPointsControlProps) {
  const backend = useBackend()
  const theme = useTheme()
  const { language, t, tPlural } = useT()
  const renderer = useGpuixRequired()
  const trigger = useRef<PublicInstance | null>(null)
  const dismissedAt = useRef(0)
  const pending = useRef(false)
  const mounted = useRef(false)
  const [redemption, setRedemption] = useState<Redemption>({ kind: 'idle' })
  const key = channelSlug.toLowerCase()
  const balance = useStoreSelector(twitchActivitiesStore, (channels) => {
    const state = channels.get(key)
    const snapshot = state?.snapshot
    return state?.error || snapshot?.errors.pointsBalance || snapshot?.errors.rewards
      ? undefined
      : snapshot?.pointsBalance
  })
  const rewards = useStoreSelector(
    twitchActivitiesStore,
    (channels) => channels.get(key)?.snapshot?.rewards ?? EMPTY_REWARDS,
  )
  const unlockableEmotes = useStoreSelector(
    twitchActivitiesStore,
    (channels) => channels.get(key)?.snapshot?.unlockableEmotes ?? EMPTY_EMOTES,
  )
  const viewerIsSubscriber = useStoreSelector(
    twitchActivitiesStore,
    (channels) => channels.get(key)?.snapshot?.viewerIsSubscriber,
  )
  const subscribersOnly = useStoreSelector(
    channelRoomStore,
    (rooms) => rooms.get(roomKey('twitch', key))?.subscribersOnly,
  )
  const pointsName = useStoreSelector(
    twitchActivitiesStore,
    (channels) => channels.get(key)?.snapshot?.pointsName,
  )
  const pointsImageUrl = useStoreSelector(
    twitchActivitiesStore,
    (channels) => channels.get(key)?.snapshot?.pointsImageUrl,
  )
  const enabled = useMemo(
    () => rewards.filter((reward) => isRewardVisibleToViewer(reward, viewerIsSubscriber)),
    [rewards, viewerIsSubscriber],
  )
  const visible = balance !== undefined && enabled.length > 0

  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
    }
  }, [])
  useEffect(() => {
    if (open && !visible) onClose()
  }, [open, visible, onClose])

  if (balance === undefined || !enabled.length) return null

  const unlimited = isBroadcaster
  const exact = unlimited ? '∞' : balance.toLocaleString(language)
  const compact = unlimited
    ? '∞'
    : balance.toLocaleString(language, {
        notation: 'compact',
        maximumFractionDigits: 1,
      })
  const toggle = () => {
    if (Date.now() - dismissedAt.current < 250) return
    if (open) onClose()
    else {
      if (!pending.current) setRedemption({ kind: 'idle' })
      onOpen()
    }
  }
  const dismiss = () => {
    onClose()
    if (trigger.current) renderer.focusElement?.(trigger.current.id)
  }
  const dismissOutside = () => {
    dismissedAt.current = Date.now()
    onClose()
  }
  const redeem = async (
    reward: (typeof rewards)[number],
    input: string,
    emoteSelection?: EmoteSelection,
  ): Promise<void> => {
    if (pending.current) return
    pending.current = true
    setRedemption({ kind: 'pending' })
    try {
      const result = await runTwitchActivity(
        backend,
        {
          action: 'redeem_reward',
          channelSlug,
          rewardId: reward.id,
          rewardTitle: reward.title,
          rewardPrompt: reward.prompt,
          cost: reward.cost,
          input,
          ...(reward.automaticType ? { automaticType: reward.automaticType } : {}),
          ...(emoteSelection
            ? { emoteId: emoteSelection.id, emoteToken: emoteSelection.token }
            : {}),
        },
        accountId,
      )
      const rewardTitle = rewardDisplayTitle(reward, t)
      const unlockedEmote = result.unlockedEmote ?? emoteSelection
      showNotice(
        'success',
        unlockedEmote
          ? t('composer.rewards.unlockedEmote', { emote: unlockedEmote.token })
          : t('composer.rewards.success', { reward: rewardTitle }),
        unlockedEmote ? 5000 : 4000,
      )
      if (mounted.current)
        setRedemption({
          kind: 'success',
          reward: rewardTitle,
          unlockedEmote,
        })
    } catch (error) {
      if (mounted.current)
        setRedemption({
          kind: 'error',
          message: error instanceof Error ? error.message : String(error),
        })
    } finally {
      pending.current = false
    }
  }

  return (
    <div style={{ position: 'relative', alignSelf: 'flex-end', flexShrink: 0 }}>
      <div
        ref={trigger}
        testId="channel-points-button"
        role="button"
        tabIndex={0}
        aria-label={t('composer.rewards.open', {
          balance: tPlural('activities.rewards.channelPoints', balance, { count: exact }),
        })}
        aria-expanded={open}
        onClick={toggle}
        onKeyDown={(event) => {
          if (event.key !== 'enter' && event.key !== 'space') return
          event.preventDefault()
          event.stopPropagation()
          toggle()
        }}
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'center',
          paddingLeft: 6,
          paddingRight: 6,
          gap: 6,
          height: 28,
          borderRadius: 6,
          backgroundColor: open ? theme.accent.tint15 : 'transparent',
          cursor: 'pointer',
          hover: { backgroundColor: theme.fillHover },
          focusVisible: { outlineWidth: 1, outlineColor: theme.link },
        }}
      >
        <Text
          style={{
            fontSize: 12,
            fontWeight: 700,
            color: open ? theme.accent.primary : theme.text,
          }}
        >
          {compact}
        </Text>
        {pointsImageUrl ? (
          <RemoteImage
            url={pointsImageUrl}
            style={{ width: 16, height: 16 }}
            fallback={<Icon name="channelPoints" size={15} color={theme.link} />}
          />
        ) : (
          <Icon name="channelPoints" size={15} color={theme.link} />
        )}
      </div>
      {open ? (
        <RewardsPopup
          channelSlug={channelSlug}
          balance={balance}
          isBroadcaster={isBroadcaster}
          pointsName={pointsName}
          pointsImageUrl={pointsImageUrl}
          rewards={enabled}
          unlockableEmotes={unlockableEmotes}
          subscribersOnly={subscribersOnly}
          redemption={redemption}
          onRedeem={redeem}
          onClearFeedback={() => {
            if (!pending.current) setRedemption({ kind: 'idle' })
          }}
          onClose={dismiss}
          onOutside={dismissOutside}
        />
      ) : null}
    </div>
  )
})
