import { withAlpha } from '../../theme'
import { useTheme } from '../../theme-context'
import { Icon } from '../ui/Icons/Icon'
import { RemoteImage } from '../ui/Images/RemoteImage'
import type { RewardArtProps } from './types'

export function RewardArt({ reward, size, wide = false, unavailable = false }: RewardArtProps) {
  const theme = useTheme()
  const iconSize = Math.max(20, Math.floor(size * 0.5))
  const icon = <Icon name="gift" size={iconSize} color={theme.link} />
  return (
    <div
      style={{
        height: size,
        width: wide ? '100%' : size,
        flexShrink: 0,
        borderRadius: 5,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        backgroundColor: reward.backgroundColor
          ? withAlpha(reward.backgroundColor, unavailable ? 0.18 : 0.52)
          : theme.accent.tint15,
      }}
    >
      {reward.imageUrl ? (
        <RemoteImage
          url={reward.imageUrl}
          style={{ width: iconSize, height: iconSize }}
          fallback={icon}
        />
      ) : (
        icon
      )}
    </div>
  )
}
