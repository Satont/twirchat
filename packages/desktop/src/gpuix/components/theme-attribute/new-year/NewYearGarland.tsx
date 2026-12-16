import { useEffect, useState } from 'react'

import { settingsStore } from '../../../state/app'
import { useStoreSelector } from '../../../state/use-store'

const BULBS = [
  '#e74c3c',
  '#f5d76e',
  '#5bd37a',
  '#7ec8ff',
  '#ffffff',
  '#e74c3c',
  '#5bd37a',
  '#f5d76e',
]

export function NewYearGarland() {
  const active = useStoreSelector(settingsStore, (settings) => settings?.theme === 'new-year')
  const [phase, setPhase] = useState(0)

  useEffect(() => {
    if (!active) return undefined
    const timer = setInterval(() => {
      setPhase((value) => (value + 1) % 2)
    }, 900)
    return () => clearInterval(timer)
  }, [active])

  if (!active) return null

  return (
    <div
      testId="new-year-garland"
      aria-hidden
      style={{
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'flex-start',
        justifyContent: 'space-around',
        height: 10,
        paddingLeft: 12,
        paddingRight: 12,
        overflow: 'hidden',
        flexShrink: 0,
        pointerEvents: 'none',
      }}
    >
      {Array.from({ length: 24 }, (_, index) => {
        const color = BULBS[index % BULBS.length] ?? '#ffffff'
        const lit = (index + phase) % 2 === 0
        return (
          <div
            key={index}
            style={{
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              gap: 1,
            }}
          >
            <div style={{ width: 1, height: 3, backgroundColor: '#6b6b6b' }} />
            <div
              style={{
                width: 6,
                height: 6,
                borderRadius: 999,
                backgroundColor: color,
                opacity: lit ? 0.95 : 0.35,
              }}
            />
          </div>
        )
      })}
    </div>
  )
}
