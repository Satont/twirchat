import { useT } from '../../hooks/use-translation'
import { useTheme } from '../../theme/context'
import { rewardDisplayTitle } from '../twitch-activities/rewards-helpers'
import { Icon } from '../ui/Icons/Icon'
import { RemoteImage } from '../ui/Images/RemoteImage'
import { Text } from '../ui/Texts/Text'
import { RewardArt } from './RewardArt'
import type { RewardTileProps } from './types'

export function RewardTile({
  reward,
  width,
  unavailable,
  pointsName,
  pointsImageUrl,
  onClick,
}: RewardTileProps) {
  const theme = useTheme()
  const { language, t, tPlural } = useT()
  const title = rewardDisplayTitle(reward, t)
  const cost = reward.cost.toLocaleString(language)
  return (
    <div
      testId={`channel-points-reward-${reward.id}`}
      role="button"
      tabIndex={0}
      aria-label={`${title} · ${tPlural('activities.rewards.points', reward.cost, { count: cost })}`}
      onClick={onClick}
      onKeyDown={(event) => {
        if (event.key !== 'enter' && event.key !== 'space') return
        event.preventDefault()
        event.stopPropagation()
        onClick()
      }}
      style={{
        width,
        minWidth: 0,
        display: 'flex',
        flexDirection: 'column',
        gap: 5,
        padding: 6,
        borderWidth: 1,
        borderColor: theme.border,
        borderRadius: 7,
        backgroundColor: theme.surface,
        cursor: 'pointer',
        hover: { backgroundColor: theme.fillHover },
        focusVisible: { outlineWidth: 1, outlineColor: theme.link },
      }}
    >
      <RewardArt reward={reward} size={64} wide unavailable={unavailable} />
      <Text
        style={{
          fontSize: 12,
          fontWeight: 600,
          color: theme.text,
          overflow: 'hidden',
          textOverflow: 'ellipsis',
          whiteSpace: 'nowrap',
        }}
      >
        {title}
      </Text>
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 4 }}>
        {pointsImageUrl ? (
          <RemoteImage
            url={pointsImageUrl}
            style={{ width: 12, height: 12 }}
            fallback={
              <Icon name="channelPoints" size={12} color={unavailable ? theme.text2 : theme.link} />
            }
          />
        ) : (
          <Icon name="channelPoints" size={12} color={unavailable ? theme.text2 : theme.link} />
        )}
        <Text
          style={{
            flexGrow: 1,
            minWidth: 0,
            fontSize: 11,
            color: theme.text2,
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
          }}
        >
          {pointsName ? `${cost} ${pointsName}` : cost}
        </Text>
        {unavailable ? <Icon name="lock" size={12} color={theme.text2} /> : null}
      </div>
    </div>
  )
}
