import { motion } from '@gpuix/react'
import { useEffect, useState } from 'react'

import { settingsStore } from '../../../state/app'
import { useStoreSelector } from '../../../state/use-store'
import { Text } from '../../ui/Text'

interface Flake {
  left: number
  top: number
  size: number
  opacity: number
  speed: number
  cycle: number
}

const MAX_TOP = 900
const TICK_MS = 400

function createFlake(
  left: number,
  top: number,
  size: number,
  opacity: number,
  speed: number,
): Flake {
  return { left, top, size, opacity, speed, cycle: 0 }
}

const INITIAL_FLAKES: readonly Flake[] = [
  createFlake(40, 20, 14, 0.18, 10),
  createFlake(120, 120, 10, 0.12, 7),
  createFlake(220, 60, 18, 0.14, 12),
  createFlake(340, 180, 12, 0.1, 8),
  createFlake(460, 30, 16, 0.16, 11),
  createFlake(580, 150, 11, 0.12, 7),
  createFlake(700, 80, 17, 0.14, 12),
  createFlake(820, 200, 13, 0.1, 8),
  createFlake(940, 100, 10, 0.12, 9),
]

export function NewYearSnow() {
  const themeId = useStoreSelector(settingsStore, (settings) => settings?.theme ?? null)
  const active = themeId === 'new-year'
  const [flakes, setFlakes] = useState<readonly Flake[]>(INITIAL_FLAKES)

  useEffect(() => {
    if (!active) return
    const timer = setInterval(() => {
      setFlakes((prev) =>
        prev.map((flake) => {
          if (flake.top > MAX_TOP) {
            return { ...flake, top: -24, cycle: flake.cycle + 1 }
          }
          return { ...flake, top: flake.top + flake.speed }
        }),
      )
    }, TICK_MS)
    return () => clearInterval(timer)
  }, [active])

  if (!active) return null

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
      {flakes.map((flake, index) => (
        <motion.div
          key={`${index}-${flake.cycle}`}
          initial={{ top: flake.top }}
          animate={{ top: flake.top }}
          transition={{ duration: TICK_MS / 1000, ease: 'linear' }}
          style={{
            position: 'absolute',
            left: flake.left,
            opacity: flake.opacity,
            pointerEvents: 'none',
          }}
        >
          <Text style={{ fontSize: flake.size, color: '#ffffff' }}>{'❄'}</Text>
        </motion.div>
      ))}
    </div>
  )
}
