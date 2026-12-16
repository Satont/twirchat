import { useEffect, useState } from 'react'

import { settingsStore } from '../../../state/app'
import { useStoreSelector } from '../../../state/use-store'
import {
  SNOW_FRAME_INTERVAL_MS,
  SNOWFLAKE_POOL,
  computeSnowflakeFrame,
  snowflakeCountForArea,
} from './snowflakes'

interface SnowBounds {
  readonly width: number
  readonly height: number
}

const EMPTY_BOUNDS: SnowBounds = { width: 0, height: 0 }

export function NewYearSnow() {
  const active = useStoreSelector(settingsStore, (settings) => settings?.theme === 'new-year')
  const [bounds, setBounds] = useState<SnowBounds>(EMPTY_BOUNDS)
  const [elapsedSeconds, setElapsedSeconds] = useState(0)
  const hasBounds = bounds.width > 0 && bounds.height > 0

  useEffect(() => {
    if (!active || !hasBounds) return undefined
    const startedAt = performance.now()
    const timer = setInterval(() => {
      setElapsedSeconds((performance.now() - startedAt) / 1000)
    }, SNOW_FRAME_INTERVAL_MS)
    return () => clearInterval(timer)
  }, [active, hasBounds])

  if (!active) return null

  const flakeCount = snowflakeCountForArea(bounds.width, bounds.height)

  return (
    <div
      testId="new-year-snow"
      aria-hidden
      onLayout={(event) => {
        if (event.width === undefined || event.height === undefined) return
        const width = Math.round(event.width)
        const height = Math.round(event.height)
        setBounds((current) =>
          current.width === width && current.height === height ? current : { width, height },
        )
      }}
      style={{
        position: 'absolute',
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
        pointerEvents: 'none',
        userSelect: 'none',
        overflow: 'hidden',
      }}
    >
      {flakeCount > 0
        ? SNOWFLAKE_POOL.slice(0, flakeCount).map((flake) => {
            const frame = computeSnowflakeFrame(flake, elapsedSeconds, bounds.width, bounds.height)
            return (
              <div
                key={frame.id}
                style={{
                  position: 'absolute',
                  left: frame.left,
                  top: frame.top,
                  width: frame.size,
                  height: frame.size,
                  borderRadius: 999,
                  backgroundColor: '#eef6ff',
                  opacity: frame.opacity,
                  pointerEvents: 'none',
                }}
              />
            )
          })
        : null}
    </div>
  )
}
