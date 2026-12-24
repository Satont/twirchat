import { useMemo, type ReactNode } from 'react'

import {
  ACTIVE,
  CROSS_TO_RIGHT,
  NODE_R,
  RING_R,
  STROKE,
  STROKE_WIDTH,
  TRUNK_X,
  usePeripheralCircuitNav,
  type CircuitNode,
} from '@/hooks/pages/home/usePeripheralCircuitNav'

interface PeripheralCircuitNavProps {
  children: ReactNode
}

function buildPaths(nodes: CircuitNode[], width: number): string[] {
  const first = nodes[0]
  if (!first) return []
  const result: string[] = []
  const leftX = TRUNK_X
  const rightX = width - TRUNK_X
  const parts: string[] = []

  const visit = (node: CircuitNode): void => {
    const trunk = node.side === 'right' ? rightX : leftX
    parts.push(`V ${node.y}`, `H ${node.x}`, `H ${trunk}`)
  }

  parts.push(`M ${first.x} ${first.y}`)
  const firstTrunk = first.side === 'right' ? rightX : leftX
  parts.push(`H ${firstTrunk}`)

  for (let index = 1; index < nodes.length; index++) {
    const node = nodes[index]
    const prev = nodes[index - 1]
    if (!node || !prev) continue
    const trunk = node.side === 'right' ? rightX : leftX
    const prevTrunk = prev.side === 'right' ? rightX : leftX
    const midY = node.safeY - 12

    if (CROSS_TO_RIGHT.has(node.id) && node.textLeft !== undefined) {
      const next = nodes[index + 1]
      parts.push(`V ${node.y}`, `H ${node.textLeft - 10}`)
      result.push(parts.join(' '))
      parts.length = 0
      parts.push(`M ${node.x} ${node.y}`, `H ${rightX}`)
      if (next && next.textLeft !== undefined && next.textRight !== undefined) {
        const gap = 10
        parts.push(`V ${next.y}`, `H ${next.textRight + gap}`)
        result.push(parts.join(' '))
        parts.length = 0
        parts.push(`M ${next.textLeft - gap} ${next.y}`, `H ${leftX}`)
      } else if (next) {
        parts.push(`V ${next.y}`, `H ${leftX}`)
      }
      continue
    }

    if (CROSS_TO_RIGHT.has(prev.id)) continue
    if (trunk !== prevTrunk) parts.push(`V ${midY}`, `H ${trunk}`)
    visit(node)
  }

  if (parts.length > 0) result.push(parts.join(' '))
  return result
}

export function PeripheralCircuitNav({ children }: PeripheralCircuitNavProps) {
  const { containerRef, layout } = usePeripheralCircuitNav()
  const paths = useMemo(() => buildPaths(layout.nodes, layout.width), [layout.nodes, layout.width])

  return (
    <div ref={containerRef} className="relative">
      {layout.height > 0 && layout.nodes.length > 0 ? (
        <svg
          className="pointer-events-none absolute top-0 left-0 hidden lg:block"
          width={layout.width}
          height={layout.height}
          viewBox={`0 0 ${layout.width} ${layout.height}`}
          fill="none"
          aria-hidden="true"
        >
          {paths.map((d, index) => (
            <path
              key={index}
              d={d}
              stroke={STROKE}
              strokeWidth={1}
              strokeDasharray="6 6"
              opacity={0.55}
            />
          ))}
          {layout.nodes.map((node) => {
            const strokeColor = node.active ? ACTIVE : STROKE
            const glowColor = node.active ? 'rgba(139,92,246,0.22)' : 'rgba(9,9,11,0.9)'
            return (
              <g key={node.id}>
                <circle
                  cx={node.x}
                  cy={node.y}
                  r={RING_R + 3}
                  stroke={strokeColor}
                  strokeWidth={1}
                  fill={node.active ? 'rgba(139,92,246,0.10)' : 'transparent'}
                  opacity={0.7}
                />
                <circle
                  cx={node.x}
                  cy={node.y}
                  r={RING_R}
                  stroke={strokeColor}
                  strokeWidth={STROKE_WIDTH}
                  fill={glowColor}
                />
                <circle
                  cx={node.x}
                  cy={node.y}
                  r={NODE_R}
                  fill={node.active ? ACTIVE : '#2a2640'}
                />
                <circle cx={node.x} cy={node.y} r={2} fill={node.active ? '#C4B5FD' : STROKE} />
              </g>
            )
          })}
        </svg>
      ) : null}
      <div>{children}</div>
    </div>
  )
}
