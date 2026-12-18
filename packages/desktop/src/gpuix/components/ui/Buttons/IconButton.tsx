import { useTheme } from '../../../theme/context'
import { Icon, type IconName } from '../Icons/Icon'

interface IconButtonProps {
  icon: IconName
  onClick: () => void
  label?: string
  size?: number
  iconSize?: number
  color?: string
  hoverColor?: string
  disabled?: boolean
  testId?: string
  style?: Record<string, unknown>
}

export function IconButton({
  icon,
  onClick,
  label,
  size = 28,
  iconSize = 16,
  color,
  hoverColor,
  disabled = false,
  testId,
  style,
}: IconButtonProps) {
  const theme = useTheme()
  const iconColor = color ?? theme.text2

  return (
    <div
      testId={testId}
      role="button"
      tabIndex={disabled ? -1 : 0}
      aria-label={label}
      aria-disabled={disabled ? true : undefined}
      onClick={disabled ? undefined : onClick}
      onKeyDown={(event) => {
        if (disabled) return
        if (event.key !== 'enter' && event.key !== 'space') return
        event.preventDefault()
        onClick()
      }}
      style={{
        width: size,
        height: size,
        flexShrink: 0,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        borderRadius: 6,
        cursor: disabled ? 'default' : 'pointer',
        opacity: disabled ? 0.5 : 1,
        hover: disabled ? undefined : { backgroundColor: hoverColor ?? theme.fillHover },
        focusVisible: disabled ? undefined : { outlineWidth: 1, outlineColor: theme.link },
        ...style,
      }}
    >
      <Icon name={icon} size={iconSize} color={iconColor} />
    </div>
  )
}
