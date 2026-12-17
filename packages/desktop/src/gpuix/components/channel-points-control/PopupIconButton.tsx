import { useTheme } from '../../theme-context'
import { Icon } from '../ui/Icons/Icon'
import type { PopupIconButtonProps } from './types'

export function PopupIconButton({ icon, label, testId, onClick }: PopupIconButtonProps) {
  const theme = useTheme()
  return (
    <div
      testId={testId}
      role="button"
      tabIndex={0}
      aria-label={label}
      onClick={onClick}
      onKeyDown={(event) => {
        if (event.key !== 'enter' && event.key !== 'space') return
        event.preventDefault()
        event.stopPropagation()
        onClick()
      }}
      style={{
        width: 26,
        height: 26,
        flexShrink: 0,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        borderRadius: 5,
        cursor: 'pointer',
        hover: { backgroundColor: theme.fillHover },
        focusVisible: { outlineWidth: 1, outlineColor: theme.link },
      }}
    >
      <Icon name={icon} size={15} color={theme.text2} />
    </div>
  )
}
