/**
 * Keeps at most one emote hover preview open in a picker.
 *
 * GPUIX tooltips close 80ms after the pointer leaves a trigger, while the next
 * preview opens immediately once the provider's skip delay is active. Sweeping
 * the pointer across the picker grid therefore stacks previews from different
 * cells. Claiming a preview synchronously closes the previous one.
 */
export interface EmotePreviewGroup {
  register(id: string, close: () => void): () => void
  claim(id: string): void
  release(id: string): void
}

export function createEmotePreviewGroup(): EmotePreviewGroup {
  let activeId: string | null = null
  const closers = new Map<string, () => void>()

  return {
    register(id, close) {
      closers.set(id, close)
      return () => {
        if (closers.get(id) !== close) return
        closers.delete(id)
        if (activeId === id) activeId = null
      }
    },
    claim(id) {
      if (activeId === id) return
      const previousId = activeId
      activeId = id
      if (previousId !== null && previousId !== id) closers.get(previousId)?.()
    },
    release(id) {
      if (activeId === id) activeId = null
    },
  }
}
