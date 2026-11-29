import type { LayoutNode, PanelNode } from '@twirchat/shared/types'

export const MAX_LAYOUT_PANELS = 64

export function countPanels(node: LayoutNode): number {
  if (node.type === 'panel') return 1
  return node.children.reduce((sum, child) => sum + countPanels(child), 0)
}

export function findPanelById(node: LayoutNode, id: string): PanelNode | null {
  if (node.type === 'panel' && node.id === id) return node
  if (node.type === 'split') {
    for (const child of node.children) {
      const found = findPanelById(child, id)
      if (found) return found
    }
  }
  return null
}
