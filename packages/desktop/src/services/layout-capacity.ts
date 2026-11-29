import type { LayoutNode } from '@twirchat/shared/types'

export const MAX_LAYOUT_PANELS = 64

export function countPanels(node: LayoutNode): number {
  if (node.type === 'panel') return 1
  return node.children.reduce((sum, child) => sum + countPanels(child), 0)
}
