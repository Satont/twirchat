import { useCallback, useEffect, useId, useState } from 'react'

import type { HoverPreviewGroup } from '../state/hover-preview-group'

export interface HoverPreviewState {
  open: boolean
  onOpenChange: (open: boolean) => void
}

/** Controlled tooltip state that claims its group before opening. */
export function useHoverPreview(group: HoverPreviewGroup): HoverPreviewState {
  const previewId = useId()
  const [open, setOpen] = useState(false)
  const close = useCallback(() => setOpen(false), [])
  useEffect(() => group.register(previewId, close), [close, group, previewId])
  const onOpenChange = useCallback(
    (nextOpen: boolean) => {
      if (nextOpen) group.claim(previewId)
      else group.release(previewId)
      setOpen(nextOpen)
    },
    [group, previewId],
  )
  return { open, onOpenChange }
}
