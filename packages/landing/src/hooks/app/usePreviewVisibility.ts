import { useEffect, useState, type RefObject } from 'react'

export function usePreviewVisibility(targetRef: RefObject<HTMLElement | null>): boolean {
  const [inViewport, setInViewport] = useState(false)
  const [tabVisible, setTabVisible] = useState(true)
  const [reducedMotion, setReducedMotion] = useState(false)

  useEffect(() => {
    if (typeof window !== 'undefined') {
      setReducedMotion(window.matchMedia('(prefers-reduced-motion: reduce)').matches)
    }

    const handleVisibilityChange = (): void => {
      if (typeof document === 'undefined') return
      setTabVisible(document.visibilityState === 'visible')
    }

    if (typeof document !== 'undefined') {
      setTabVisible(document.visibilityState === 'visible')
      document.addEventListener('visibilitychange', handleVisibilityChange)
    }

    const el = targetRef.current
    if (!el || typeof IntersectionObserver === 'undefined') {
      return () => {
        if (typeof document !== 'undefined') {
          document.removeEventListener('visibilitychange', handleVisibilityChange)
        }
      }
    }

    const observer = new IntersectionObserver(
      (entries) => {
        const entry = entries[0]
        if (entry) {
          setInViewport(entry.isIntersecting)
        }
      },
      { threshold: 0.1 },
    )
    observer.observe(el)

    return () => {
      observer.disconnect()
      if (typeof document !== 'undefined') {
        document.removeEventListener('visibilitychange', handleVisibilityChange)
      }
    }
  }, [targetRef])

  return inViewport && tabVisible && !reducedMotion
}
