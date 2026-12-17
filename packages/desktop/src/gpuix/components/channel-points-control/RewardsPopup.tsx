import { useWindowSize } from '@gpuix/react'
import type { TwitchEmoteModification } from '@twirchat/shared/twitch-activities'
import { useState } from 'react'

import { runUiTask } from '../../hooks/run-ui-task'
import { useT } from '../../hooks/use-translation'
import { useOverlayClose } from '../../state/overlays'
import { withAlpha } from '../../theme'
import { useTheme } from '../../theme-context'
import {
  eligibleEmotesForReward,
  isChatMessageReward,
  isEmotePickerReward,
  rewardDisplayPrompt,
  rewardDisplayTitle,
  rewardUnavailableReason,
  twitchEmoteImageUrl,
} from '../twitch-activities/rewards-helpers'
import { Badge } from '../ui/Badges/Badge'
import { ActionButton, FormError } from '../ui/Forms/Form'
import { Icon } from '../ui/Icons/Icon'
import { RemoteImage } from '../ui/Images/RemoteImage'
import { Text } from '../ui/Texts/Text'
import { EMPTY_EMOTES, INPUT_LIMIT, MARGIN, MAX_HEIGHT, MAX_WIDTH } from './consts'
import { PopupIconButton } from './PopupIconButton'
import { RewardArt } from './RewardArt'
import { RewardEmotePicker } from './RewardEmotePicker'
import { RewardInput } from './RewardInput'
import { RewardTile } from './RewardTile'
import type { EmoteSelection, RewardsPopupProps } from './types'

export function RewardsPopup({
  channelSlug,
  balance,
  isBroadcaster = false,
  pointsName,
  pointsImageUrl,
  rewards,
  unlockableEmotes,
  subscribersOnly,
  redemption,
  onRedeem,
  onClearFeedback,
  onClose,
  onOutside,
}: RewardsPopupProps) {
  const theme = useTheme()
  const { language, t, tPlural } = useT()
  const { width, height } = useWindowSize()
  const popupWidth = Math.max(1, Math.min(MAX_WIDTH, width - 2 * MARGIN))
  const popupHeight = Math.max(1, Math.min(MAX_HEIGHT, height - 60))
  const [rewardId, setRewardId] = useState<string | null>(null)
  const [input, setInput] = useState('')
  const [selectedEmoteId, setSelectedEmoteId] = useState<string | null>(null)
  const [selectedModId, setSelectedModId] = useState<string | null>(null)
  const [emoteSearch, setEmoteSearch] = useState('')
  const reward =
    redemption.kind === 'success' ? undefined : rewards.find((entry) => entry.id === rewardId)
  const busy = redemption.kind === 'pending'
  const inputLength = Array.from(input.trim()).length
  const effectiveBalance = isBroadcaster ? Number.MAX_SAFE_INTEGER : balance
  const balanceLabel = isBroadcaster ? '∞' : balance.toLocaleString(language)
  const availability = { balance: effectiveBalance, subscribersOnly, unlockableEmotes }
  const unavailable = reward ? rewardUnavailableReason(reward, availability, t) : undefined
  const rewardPrompt = reward ? rewardDisplayPrompt(reward, t) : undefined
  const eligibleEmotes = reward ? eligibleEmotesForReward(reward, unlockableEmotes) : EMPTY_EMOTES
  const selectedEmote = eligibleEmotes.find((entry) => entry.id === selectedEmoteId)
  const selectedMod: TwitchEmoteModification | undefined =
    reward?.automaticType === 'CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK'
      ? selectedEmote?.modifications.find((entry) => entry.id === selectedModId)
      : undefined
  const emoteSelection: EmoteSelection | undefined =
    reward?.automaticType === 'CHOSEN_SUB_EMOTE_UNLOCK' && selectedEmote
      ? { id: selectedEmote.id, token: selectedEmote.token }
      : reward?.automaticType === 'CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK' && selectedMod
        ? { id: selectedMod.id, token: selectedMod.token }
        : undefined
  const columnCount = popupWidth >= 254 ? 2 : 1
  const tileWidth = Math.max(1, Math.floor((popupWidth - 29 - (columnCount - 1) * 8) / columnCount))

  useOverlayClose(true, onClose)

  const selectReward = (id: string | null) => {
    setRewardId(id)
    setInput('')
    setSelectedEmoteId(null)
    setSelectedModId(null)
    setEmoteSearch('')
    onClearFeedback()
  }

  return (
    <anchored deferred side="top" align="end" gap={MARGIN} fit="snap" snapMargin={MARGIN}>
      <div
        testId="channel-points-popup"
        onMouseDownOutside={onOutside}
        style={{
          width: popupWidth,
          maxHeight: popupHeight,
          overflow: 'hidden',
          display: 'flex',
          flexDirection: 'column',
          backgroundColor: theme.surface2,
          borderWidth: 1,
          borderColor: theme.dialogBorder,
          borderTopLeftRadius: 10,
          borderTopRightRadius: 10,
          boxShadow: {
            offsetX: 0,
            offsetY: 8,
            blurRadius: 24,
            spreadRadius: 0,
            color: '#00000055',
          },
        }}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 8,
            paddingTop: 10,
            paddingBottom: 10,
            paddingLeft: 16,
            paddingRight: 16,
            borderBottomWidth: 1,
            borderColor: theme.border,
            flexShrink: 0,
          }}
        >
          {reward ? (
            <PopupIconButton
              icon="chevronLeft"
              label={t('common.back')}
              testId="channel-points-back"
              onClick={() => selectReward(null)}
            />
          ) : null}
          <Text
            style={{
              fontSize: 12,
              fontWeight: 600,
              paddingBottom: 2,
              color: theme.text2,
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
              flexShrink: 1,
            }}
          >
            {`@${channelSlug}`}
          </Text>
          <div style={{ flexGrow: 1 }} />
          <div
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              gap: 4,
              minWidth: 0,
            }}
          >
            <Text style={{ fontSize: 12, fontWeight: 700, color: theme.text }}>{balanceLabel}</Text>
            <Badge
              size="sm"
              backgroundColor={theme.fill}
              color={theme.text2}
              style={{
                borderRadius: 999,
                maxWidth: 180,
                overflow: 'hidden',
                paddingLeft: 4,
                paddingRight: 6,
                paddingTop: 2,
                paddingBottom: 2,
                gap: 4,
              }}
            >
              <div
                style={{
                  display: 'flex',
                  flexDirection: 'row',
                  alignItems: 'center',
                  gap: 4,
                  minWidth: 0,
                }}
              >
                {pointsImageUrl ? (
                  <RemoteImage
                    url={pointsImageUrl}
                    style={{ width: 14, height: 14 }}
                    fallback={<Icon name="channelPoints" size={14} color={theme.link} />}
                  />
                ) : (
                  <Icon name="channelPoints" size={14} color={theme.link} />
                )}
                {pointsName ? (
                  <Text
                    style={{
                      fontSize: 11,
                      fontWeight: 600,
                      color: theme.text2,
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {pointsName}
                  </Text>
                ) : null}
              </div>
            </Badge>
          </div>
          <PopupIconButton
            icon="close"
            label={t('common.close')}
            testId="channel-points-close"
            onClick={onClose}
          />
        </div>
        <div
          key={reward?.id ?? 'catalog'}
          style={{
            display: 'flex',
            flexDirection: 'column',
            padding: 11,
            gap: 9,
            minHeight: 0,
            flexShrink: 1,
            overflowY: 'scroll',
            scrollbarWidth: 2,
            scrollbarColor: theme.scrollbar,
          }}
        >
          {redemption.kind === 'success' ? (
            <div
              testId="channel-points-feedback"
              style={{
                display: 'flex',
                flexDirection: 'row',
                alignItems: 'center',
                gap: 8,
                padding: 8,
                borderRadius: 7,
                borderWidth: 1,
                borderColor: withAlpha(theme.successText, 0.35),
                backgroundColor: withAlpha(theme.successText, 0.12),
                flexShrink: 0,
              }}
            >
              {redemption.unlockedEmote ? (
                <RemoteImage
                  url={twitchEmoteImageUrl(redemption.unlockedEmote.id)}
                  objectFit="contain"
                  style={{ width: 28, height: 28, flexShrink: 0 }}
                  fallback={<Icon name="smile" size={18} color={theme.successText} />}
                />
              ) : (
                <Icon name="check" size={16} color={theme.successText} />
              )}
              <div style={{ display: 'flex', flexDirection: 'column', gap: 2, minWidth: 0 }}>
                <Text
                  style={{
                    fontSize: 12,
                    fontWeight: 600,
                    color: theme.successText,
                    whiteSpace: 'normal',
                  }}
                >
                  {redemption.unlockedEmote
                    ? t('composer.rewards.unlockedEmote', {
                        emote: redemption.unlockedEmote.token,
                      })
                    : t('composer.rewards.success', { reward: redemption.reward })}
                </Text>
                {redemption.unlockedEmote ? (
                  <Text style={{ fontSize: 11, color: theme.text2, whiteSpace: 'normal' }}>
                    {t('composer.rewards.unlockedEmoteHint')}
                  </Text>
                ) : null}
              </div>
            </div>
          ) : null}
          {redemption.kind === 'error' ? (
            <div testId="channel-points-error">
              <FormError>{redemption.message}</FormError>
            </div>
          ) : null}
          {busy && !reward ? (
            <Text style={{ fontSize: 12, color: theme.text2 }}>
              {t('composer.rewards.redeeming')}
            </Text>
          ) : null}
          {reward ? (
            <>
              <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 10 }}>
                <RewardArt reward={reward} size={44} />
                <div style={{ display: 'flex', flexDirection: 'column', gap: 2, minWidth: 0 }}>
                  <Text style={{ fontSize: 15, fontWeight: 700, color: theme.text }}>
                    {rewardDisplayTitle(reward, t)}
                  </Text>
                  <div
                    style={{
                      display: 'flex',
                      flexDirection: 'row',
                      alignItems: 'center',
                      gap: 4,
                      minWidth: 0,
                    }}
                  >
                    <Text style={{ fontSize: 12, fontWeight: 700, color: theme.text }}>
                      {reward.cost.toLocaleString(language)}
                    </Text>
                    <Badge
                      size="sm"
                      backgroundColor={theme.fill}
                      color={theme.text2}
                      style={{
                        borderRadius: 999,
                        maxWidth: 180,
                        overflow: 'hidden',
                        paddingLeft: 4,
                        paddingRight: 6,
                        paddingTop: 2,
                        paddingBottom: 2,
                        gap: 4,
                      }}
                    >
                      <div
                        style={{
                          display: 'flex',
                          flexDirection: 'row',
                          alignItems: 'center',
                          gap: 4,
                          minWidth: 0,
                        }}
                      >
                        {pointsImageUrl ? (
                          <RemoteImage
                            url={pointsImageUrl}
                            style={{ width: 14, height: 14 }}
                            fallback={<Icon name="channelPoints" size={14} color={theme.link} />}
                          />
                        ) : (
                          <Icon name="channelPoints" size={14} color={theme.link} />
                        )}
                        {pointsName ? (
                          <Text
                            style={{
                              fontSize: 11,
                              fontWeight: 600,
                              color: theme.text2,
                              overflow: 'hidden',
                              textOverflow: 'ellipsis',
                              whiteSpace: 'nowrap',
                            }}
                          >
                            {pointsName}
                          </Text>
                        ) : null}
                      </div>
                    </Badge>
                  </div>
                </div>
              </div>
              {rewardPrompt ? (
                <Text style={{ fontSize: 12, color: theme.text2 }}>{rewardPrompt}</Text>
              ) : null}
              {reward.isInputRequired ? (
                <RewardInput
                  value={input}
                  inputTooLong={inputLength > INPUT_LIMIT}
                  onChange={setInput}
                  onClose={onClose}
                />
              ) : null}
              {isEmotePickerReward(reward) && eligibleEmotes.length > 0 ? (
                <RewardEmotePicker
                  emotes={eligibleEmotes}
                  modifyMode={reward.automaticType === 'CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK'}
                  search={emoteSearch}
                  selectedEmote={selectedEmote}
                  selectedModId={selectedModId}
                  onSearchChange={setEmoteSearch}
                  onSelectEmote={(emoteId) => {
                    setSelectedEmoteId(emoteId)
                    setSelectedModId(null)
                  }}
                  onSelectMod={setSelectedModId}
                  onClose={onClose}
                />
              ) : null}
              {unavailable ? (
                <Text style={{ fontSize: 12, color: theme.warningText }}>{unavailable}</Text>
              ) : null}
              <ActionButton
                testId="channel-points-redeem"
                primary
                disabled={
                  busy ||
                  !!unavailable ||
                  (reward.isInputRequired && (!inputLength || inputLength > INPUT_LIMIT)) ||
                  (isEmotePickerReward(reward) && !emoteSelection)
                }
                onClick={() => {
                  const message = reward.isInputRequired ? input.trim() : ''
                  runUiTask(onRedeem(reward, message, emoteSelection))
                }}
                style={{ alignItems: 'center' }}
              >
                {busy
                  ? t('composer.rewards.redeeming')
                  : t(
                      isChatMessageReward(reward)
                        ? 'composer.rewards.send'
                        : 'composer.rewards.redeem',
                      {
                        cost: tPlural('activities.rewards.points', reward.cost, {
                          count: reward.cost.toLocaleString(language),
                        }),
                      },
                    )}
              </ActionButton>
            </>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}>
              {rewards.map((entry) => (
                <RewardTile
                  key={entry.id}
                  reward={entry}
                  width={tileWidth}
                  unavailable={!!rewardUnavailableReason(entry, availability, t)}
                  pointsName={pointsName}
                  pointsImageUrl={pointsImageUrl}
                  onClick={() => selectReward(entry.id)}
                />
              ))}
            </div>
          )}
        </div>
      </div>
    </anchored>
  )
}
