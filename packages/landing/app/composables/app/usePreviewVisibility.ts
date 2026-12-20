import { computed, onMounted, onUnmounted, ref, watch, type ComputedRef, type Ref } from 'vue'

export function usePreviewVisibility(targetRef: Ref<HTMLElement | null>): ComputedRef<boolean> {
  const inViewport = ref(false)
  const tabVisible = ref(true)
  const reducedMotion = ref(false)

  let observer: IntersectionObserver | null = null

  function handleVisibilityChange(): void {
    if (typeof document === 'undefined') return
    tabVisible.value = document.visibilityState === 'visible'
  }

  function observeElement(el: HTMLElement | null): void {
    observer?.disconnect()
    if (!el || typeof IntersectionObserver === 'undefined') return
    observer = new IntersectionObserver(
      (entries) => {
        const entry = entries[0]
        if (entry) {
          inViewport.value = entry.isIntersecting
        }
      },
      { threshold: 0.1 },
    )
    observer.observe(el)
  }

  onMounted(() => {
    if (typeof window !== 'undefined') {
      reducedMotion.value = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    }
    if (typeof document !== 'undefined') {
      tabVisible.value = document.visibilityState === 'visible'
      document.addEventListener('visibilitychange', handleVisibilityChange)
    }
    observeElement(targetRef.value)
  })

  watch(targetRef, (el) => {
    observeElement(el)
  })

  onUnmounted(() => {
    observer?.disconnect()
    observer = null
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', handleVisibilityChange)
    }
  })

  return computed(() => inViewport.value && tabVisible.value && !reducedMotion.value)
}
