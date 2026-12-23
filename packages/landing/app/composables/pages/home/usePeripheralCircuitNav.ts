import { onMounted, onUnmounted, ref } from 'vue'

export type NodeSide = 'left' | 'right' | 'none'

export interface CircuitNode {
  id: string
  x: number
  y: number
  safeY: number
  detour: boolean
  side: NodeSide
  active: boolean
  textLeft?: number
  textRight?: number
}

export interface CircuitLayout {
  width: number
  height: number
  nodes: CircuitNode[]
}

const SECTION_IDS = [
  'features',
  'workspaces',
  'user-cards',
  'obs',
  'bots',
  'chat-density',
  'chat-appearance',
  'themes',
  'compare',
  'download',
]

export const TRUNK_X = 24
export const NODE_R = 4
export const RING_R = 9
export const STROKE = '#625B78'
export const ACTIVE = '#8B5CF6'
export const STROKE_WIDTH = 1.5

export function usePeripheralCircuitNav() {
  const containerRef = ref<HTMLElement | null>(null)
  const layout = ref<CircuitLayout>({ width: 0, height: 0, nodes: [] })
  let observer: ResizeObserver | null = null

  function update(): void {
    layout.value = build(containerRef.value)
  }

  onMounted(() => {
    update()
    observer = new ResizeObserver(update)
    observe(observer, containerRef.value)
    listen(update)
  })

  onUnmounted(() => {
    observer?.disconnect()
    unlisten(update)
    clearActive(containerRef.value)
  })

  return { containerRef, layout }
}

function build(container: HTMLElement | null): CircuitLayout {
  if (!container) return { width: 0, height: 0, nodes: [] }
  const nodes = readNodes(container)
  return {
    width: container.offsetWidth,
    height: container.offsetHeight,
    nodes: markActive(container, nodes),
  }
}

function readNodes(container: HTMLElement): CircuitNode[] {
  const rect = container.getBoundingClientRect()
  return SECTION_IDS.flatMap((id) => toList(readNode(container, rect, id)))
}

function readNode(container: HTMLElement, rect: DOMRect, id: string): CircuitNode | null {
  const section = container.querySelector<HTMLElement>(`#${CSS.escape(id)}`)
  const anchor = section?.querySelector<HTMLElement>('[data-circuit-anchor]')
  if (!section || !anchor) return null
  return makeNode(id, section, anchor, rect)
}

export const CROSS_TO_RIGHT = new Set(['workspaces', 'obs', 'chat-density', 'themes'])

function textBounds(anchor: HTMLElement): { left: number; right: number } {
  const range = document.createRange()
  range.selectNodeContents(anchor)
  const rects = range.getClientRects()
  const first = rects[0]
  const last = rects[rects.length - 1]
  if (!first || !last) {
    const box = anchor.getBoundingClientRect()
    return { left: box.left, right: box.right }
  }
  return { left: first.left, right: last.right }
}

function makeNode(
  id: string,
  section: HTMLElement,
  anchor: HTMLElement,
  rect: DOMRect,
): CircuitNode {
  const text = textBounds(anchor)
  const left = text.left - rect.left
  const right = text.right - rect.left
  const side: NodeSide = 'left'
  let x = Math.max(TRUNK_X + 34, left - 20)
  if (CROSS_TO_RIGHT.has(id)) x = right + RING_R + 8
  return {
    id,
    x,
    y: nodeY(anchor, rect),
    safeY: sectionTop(section, rect),
    detour: false,
    side,
    active: false,
    textLeft: left,
    textRight: right,
  }
}

function nodeY(anchor: HTMLElement, rect: DOMRect): number {
  const box = anchor.getBoundingClientRect()
  return box.top - rect.top + box.height * 0.5
}

function sectionTop(section: HTMLElement, rect: DOMRect): number {
  return section.getBoundingClientRect().top - rect.top + 56
}

function markActive(container: HTMLElement, nodes: CircuitNode[]): CircuitNode[] {
  const activeId = pickActive(container, nodes)
  syncActive(container, activeId)
  return nodes.map((node) => ({ ...node, active: node.id === activeId }))
}

function syncActive(container: HTMLElement, activeId: string | null): void {
  for (const id of SECTION_IDS) {
    const heading = findAnchor(container, id)
    if (heading) heading.toggleAttribute('data-circuit-active', id === activeId)
  }
}

function findAnchor(container: HTMLElement, id: string): HTMLElement | null {
  const section = container.querySelector<HTMLElement>(`#${CSS.escape(id)}`)
  return section?.querySelector<HTMLElement>('[data-circuit-anchor]') ?? null
}

function pickActive(container: HTMLElement, nodes: CircuitNode[]): string | null {
  const top = container.getBoundingClientRect().top + window.scrollY
  return closest(nodes, window.scrollY + window.innerHeight * 0.35 - top)
}

function closest(nodes: CircuitNode[], target: number): string | null {
  const first = nodes[0]
  if (!first) return null
  return nodes.reduce((best, node) => nearer(node, best, target)).id
}

function nearer(node: CircuitNode, best: CircuitNode, target: number): CircuitNode {
  return Math.abs(node.y - target) < Math.abs(best.y - target) ? node : best
}

function toList(node: CircuitNode | null): CircuitNode[] {
  return node ? [node] : []
}

function observe(observer: ResizeObserver, container: HTMLElement | null): void {
  if (container) observer.observe(container)
}

function listen(update: () => void): void {
  window.addEventListener('scroll', update, { passive: true })
  window.addEventListener('resize', update)
}

function unlisten(update: () => void): void {
  window.removeEventListener('scroll', update)
  window.removeEventListener('resize', update)
}

function clearActive(container: HTMLElement | null): void {
  if (!container) return
  for (const id of SECTION_IDS) {
    const heading = findAnchor(container, id)
    if (heading) heading.removeAttribute('data-circuit-active')
  }
}
