import { createContext, useContext, useState, type ReactNode } from 'react'

import { createHoverPreviewGroup, type HoverPreviewGroup } from '../../state/hover-preview-group'

const HoverPreviewGroupContext = createContext<HoverPreviewGroup | null>(null)

export function HoverPreviewGroupProvider({ children }: { children: ReactNode }) {
  const [group] = useState(createHoverPreviewGroup)
  return (
    <HoverPreviewGroupContext.Provider value={group}>{children}</HoverPreviewGroupContext.Provider>
  )
}

export function useHoverPreviewGroup(): HoverPreviewGroup | null {
  return useContext(HoverPreviewGroupContext)
}
