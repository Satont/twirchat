import { useState } from 'react'

import { useTextInputFocusTracking } from '../../../state/focus'
import { useTheme } from '../../../theme-context'

/** .input-sm — focus border via onFocus/onBlur state (GPUIX has no :focus). */
export function SmallInput({
  value,
  placeholder,
  width = 160,
  onChange,
}: {
  value: string
  placeholder?: string
  width?: number
  onChange: (value: string) => void
}) {
  const theme = useTheme()
  const [focused, setFocused] = useState(false)
  const focusTracking = useTextInputFocusTracking(setFocused)
  return (
    <input
      value={value}
      placeholder={placeholder}
      onChange={(event) => onChange(event.value ?? '')}
      {...focusTracking}
      theme={{ caret: theme.accent.primary }}
      style={{
        width,
        maxWidth: '100%',
        minWidth: 0,
        flexShrink: 1,
        backgroundColor: theme.surface2,
        borderWidth: 1,
        borderColor: focused ? theme.accent.primary : theme.border,
        borderRadius: 6,
        color: theme.text,
        fontSize: 13,
        paddingTop: 5,
        paddingBottom: 5,
        paddingLeft: 10,
        paddingRight: 10,
      }}
    />
  )
}
