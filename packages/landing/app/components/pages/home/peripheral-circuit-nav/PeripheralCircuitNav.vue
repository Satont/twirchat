<script setup lang="ts">
import { computed } from 'vue'

import {
  ACTIVE,
  CROSS_TO_RIGHT,
  NODE_R,
  RING_R,
  STROKE,
  STROKE_WIDTH,
  TRUNK_X,
  usePeripheralCircuitNav,
} from '@/composables/pages/home/usePeripheralCircuitNav'

const { containerRef, layout } = usePeripheralCircuitNav()

const paths = computed(() => {
  const nodes = layout.value.nodes
  const first = nodes[0]
  const result: string[] = []
  if (!first) return result
  const leftX = TRUNK_X
  const rightX = layout.value.width - TRUNK_X
  const parts: string[] = []

  function visit(node: (typeof nodes)[number]): void {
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

    const crossesToRight = CROSS_TO_RIGHT.has(node.id)
    if (crossesToRight && node.textLeft !== undefined) {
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

    if (prev && CROSS_TO_RIGHT.has(prev.id)) {
      continue
    }

    if (trunk !== prevTrunk) {
      parts.push(`V ${midY}`, `H ${trunk}`)
    }

    visit(node)
  }

  if (parts.length > 0) result.push(parts.join(' '))
  return result
})

function color(active: boolean): string {
  return active ? ACTIVE : STROKE
}

function glow(active: boolean): string {
  return active ? 'rgba(139,92,246,0.22)' : 'rgba(9,9,11,0.9)'
}
</script>

<template>
  <div ref="containerRef" class="relative">
    <svg
      v-if="layout.height > 0 && layout.nodes.length > 0"
      class="pointer-events-none absolute top-0 left-0 hidden lg:block"
      :width="layout.width"
      :height="layout.height"
      :viewBox="`0 0 ${layout.width} ${layout.height}`"
      fill="none"
      aria-hidden="true"
    >
      <path
        v-for="(d, index) in paths"
        :key="index"
        :d="d"
        :stroke="STROKE"
        :stroke-width="1"
        stroke-dasharray="6 6"
        opacity="0.55"
      />
      <g v-for="node in layout.nodes" :key="node.id">
        <circle
          :cx="node.x"
          :cy="node.y"
          :r="RING_R + 3"
          :stroke="color(node.active)"
          :stroke-width="1"
          :fill="node.active ? 'rgba(139,92,246,0.10)' : 'transparent'"
          opacity="0.7"
        />
        <circle
          :cx="node.x"
          :cy="node.y"
          :r="RING_R"
          :stroke="color(node.active)"
          :stroke-width="STROKE_WIDTH"
          :fill="glow(node.active)"
        />
        <circle :cx="node.x" :cy="node.y" :r="NODE_R" :fill="node.active ? ACTIVE : '#2a2640'" />
        <circle :cx="node.x" :cy="node.y" :r="2" :fill="node.active ? '#C4B5FD' : STROKE" />
      </g>
    </svg>
    <div>
      <slot />
    </div>
  </div>
</template>
