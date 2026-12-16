import { settingsStore } from '../../../state/app'
import { useStoreSelector } from '../../../state/use-store'
import { Text } from '../../ui/Text'

const FLAKES = [
  { left: 40, top: 24, size: 14, opacity: 0.16 },
  { left: 140, top: 120, size: 10, opacity: 0.1 },
  { left: 260, top: 64, size: 18, opacity: 0.13 },
  { left: 380, top: 180, size: 12, opacity: 0.1 },
  { left: 500, top: 36, size: 16, opacity: 0.14 },
  { left: 620, top: 150, size: 11, opacity: 0.1 },
  { left: 740, top: 84, size: 17, opacity: 0.13 },
  { left: 860, top: 200, size: 13, opacity: 0.1 },
  { left: 960, top: 110, size: 10, opacity: 0.12 },
] as const

export function NewYearSnow() {
  const themeId = useStoreSelector(settingsStore, (settings) => settings?.theme ?? null)
  if (themeId !== 'new-year') return null

  return (
    <div
      aria-hidden
      style={{
        position: 'absolute',
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
        pointerEvents: 'none',
        overflow: 'hidden',
      }}
    >
      {FLAKES.map((flake, index) => (
        <div
          key={index}
          style={{
            position: 'absolute',
            left: flake.left,
            top: flake.top,
            opacity: flake.opacity,
            pointerEvents: 'none',
          }}
        >
          <Text style={{ fontSize: flake.size, color: '#ffffff' }}>{'❄'}</Text>
        </div>
      ))}
    </div>
  )
}
