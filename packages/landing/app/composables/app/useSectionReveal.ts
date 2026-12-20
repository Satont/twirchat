import { onMounted, onUnmounted } from 'vue'

export function useSectionReveal(): void {
  let observer: IntersectionObserver | null = null
  let rafId: number | null = null

  onMounted(() => {
    if (typeof window === 'undefined' || typeof IntersectionObserver === 'undefined') return

    const root = document.documentElement
    const sections = Array.from(document.querySelectorAll('main > section'))
    if (sections.length === 0) return

    root.classList.add('reveal-armed')

    observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) {
            entry.target.classList.add('is-revealed')
            observer?.unobserve(entry.target)
          }
        }
      },
      { threshold: 0.08, rootMargin: '0px 0px -32px 0px' },
    )

    for (const section of sections) {
      observer.observe(section)
    }

    rafId = window.requestAnimationFrame(() => {
      const viewportHeight = window.innerHeight
      for (const section of sections) {
        const rect = section.getBoundingClientRect()
        if (rect.top < viewportHeight * 0.95 && rect.bottom > 0) {
          section.classList.add('is-revealed')
          observer?.unobserve(section)
        }
      }
    })
  })

  onUnmounted(() => {
    if (rafId !== null) window.cancelAnimationFrame(rafId)
    observer?.disconnect()
    observer = null
  })
}
