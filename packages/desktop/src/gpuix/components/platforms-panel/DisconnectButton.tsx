import { useState } from 'react'

import { useT } from '../../hooks/use-translation'
import { useTheme } from '../../theme/context'
import { Text } from '../ui/Texts/Text'

/** Ghost "Disconnect" button — hover recolors the label, so it needs state. */
export function DisconnectButton({ onClick }: { onClick: () => void }) {
  const { t } = useT()
  const theme = useTheme()
  const [hovered, setHovered] = useState(false)

  return (
    <div
      onClick={onClick}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      style={{
        backgroundColor: hovered ? 'rgba(239, 68, 68, 0.12)' : 'rgba(255, 255, 255, 0.06)',
        borderWidth: 1,
        borderColor: hovered ? 'rgba(239, 68, 68, 0.3)' : theme.border,
        borderRadius: 8,
        paddingTop: 7,
        paddingBottom: 7,
        paddingLeft: 14,
        paddingRight: 14,
        cursor: 'pointer',
        flexShrink: 0,
      }}
    >
      <Text
        style={{
          fontSize: 13,
          fontWeight: 600,
          color: hovered ? '#ef4444' : theme.text2,
        }}
      >
        {t('common.disconnect')}
      </Text>
    </div>
  )
}
