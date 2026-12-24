import { useCallback, useEffect, useRef, useState, type MouseEvent } from 'react'

const DEFAULT_COOLDOWN_MS = 4000

export function useDownloadCooldown(durationMs = DEFAULT_COOLDOWN_MS) {
  const [active, setActive] = useState<Record<string, boolean>>({})
  const timersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map())

  const clearKey = useCallback((key: string): void => {
    timersRef.current.delete(key)
    setActive((prev) => ({ ...prev, [key]: false }))
  }, [])

  const isCoolingDown = useCallback((key: string): boolean => Boolean(active[key]), [active])

  const startCooldown = useCallback(
    (key: string): void => {
      setActive((prev) => ({ ...prev, [key]: true }))
      const prev = timersRef.current.get(key)
      if (prev !== undefined) clearTimeout(prev)
      timersRef.current.set(
        key,
        setTimeout(() => clearKey(key), durationMs),
      )
    },
    [clearKey, durationMs],
  )

  const handleDownloadClick = useCallback(
    (event: MouseEvent, key: string, href: string): void => {
      if (href.startsWith('#')) return
      if (isCoolingDown(key)) {
        event.preventDefault()
        return
      }
      startCooldown(key)
    },
    [isCoolingDown, startCooldown],
  )

  useEffect(() => {
    const timers = timersRef.current
    return () => {
      for (const timer of timers.values()) clearTimeout(timer)
      timers.clear()
    }
  }, [])

  return { isCoolingDown, handleDownloadClick }
}
