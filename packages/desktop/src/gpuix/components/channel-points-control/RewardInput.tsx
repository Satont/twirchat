import { useState } from 'react'

import { useT } from '../../hooks/use-translation'
import { useTextInputFocusTracking } from '../../state/focus'
import { useTheme } from '../../theme-context'
import { FormError, FormField } from '../ui/Forms/Form'
import { INPUT_LIMIT } from './consts'
import type { RewardInputProps } from './types'

export function RewardInput({ value, inputTooLong, onChange, onClose }: RewardInputProps) {
  const theme = useTheme()
  const { t } = useT()
  const [focused, setFocused] = useState(false)
  const focus = useTextInputFocusTracking(setFocused)
  const label = t('activities.rewards.redemptionMessage')
  return (
    <FormField label={label}>
      <textarea
        testId="channel-points-input"
        aria-label={label}
        value={value}
        minRows={2}
        maxRows={3}
        {...focus}
        onChange={(event) => onChange(event.value ?? '')}
        onKeyDown={(event) => {
          if (event.key !== 'escape') return
          event.preventDefault()
          event.stopPropagation()
          onClose()
        }}
        theme={{ caret: theme.accent.primary }}
        style={{
          minWidth: 0,
          padding: 7,
          borderWidth: 1,
          borderRadius: 5,
          borderColor: focused ? theme.link : theme.border,
          backgroundColor: theme.surface,
          color: theme.text,
          fontSize: 12,
        }}
      />
      {inputTooLong ? (
        <FormError>{t('composer.rewards.inputLimit', { limit: INPUT_LIMIT })}</FormError>
      ) : null}
    </FormField>
  )
}
