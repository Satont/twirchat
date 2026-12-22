<script setup lang="ts">
import {
  ACTIVE,
  NODE_R,
  RING_R,
  STROKE,
  STROKE_WIDTH,
  TRUNK_X,
  usePeripheralCircuitNav,
} from '@/composables/pages/home/usePeripheralCircuitNav'

const { containerRef, layout } = usePeripheralCircuitNav()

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
      <line
        :x1="TRUNK_X"
        :y1="0"
        :x2="TRUNK_X"
        :y2="layout.height"
        :stroke="STROKE"
        :stroke-width="STROKE_WIDTH"
        stroke-dasharray="6 6"
      />
      <g v-for="node in layout.nodes" :key="node.id">
        <template v-if="node.detour && node.rightSide">
          <line
            :x1="TRUNK_X"
            :y1="node.safeY"
            :x2="node.x + RING_R + 6"
            :y2="node.safeY"
            :stroke="color(node.active)"
            :stroke-width="STROKE_WIDTH"
            stroke-dasharray="4 4"
          />
          <line
            :x1="node.x + RING_R + 6"
            :y1="node.safeY"
            :x2="node.x + RING_R + 6"
            :y2="node.y"
            :stroke="color(node.active)"
            :stroke-width="STROKE_WIDTH"
            stroke-dasharray="4 4"
          />
          <line
            :x1="node.x + RING_R"
            :y1="node.y"
            :x2="node.x + RING_R + 6"
            :y2="node.y"
            :stroke="color(node.active)"
            :stroke-width="STROKE_WIDTH"
            stroke-dasharray="4 4"
          />
        </template>
        <template v-else-if="node.detour">
          <line
            :x1="TRUNK_X"
            :y1="node.safeY"
            :x2="node.x - RING_R - 6"
            :y2="node.safeY"
            :stroke="color(node.active)"
            :stroke-width="STROKE_WIDTH"
            stroke-dasharray="4 4"
          />
          <line
            :x1="node.x - RING_R - 6"
            :y1="node.safeY"
            :x2="node.x - RING_R - 6"
            :y2="node.y"
            :stroke="color(node.active)"
            :stroke-width="STROKE_WIDTH"
            stroke-dasharray="4 4"
          />
          <line
            :x1="node.x - RING_R - 6"
            :y1="node.y"
            :x2="node.x - RING_R"
            :y2="node.y"
            :stroke="color(node.active)"
            :stroke-width="STROKE_WIDTH"
            stroke-dasharray="4 4"
          />
        </template>
        <template v-else-if="node.textLeft !== undefined && node.textRight !== undefined">
          <line
            :x1="TRUNK_X"
            :y1="node.y"
            :x2="node.textLeft - 12"
            :y2="node.y"
            :stroke="color(node.active)"
            :stroke-width="STROKE_WIDTH"
            stroke-dasharray="4 4"
          />
          <line
            :x1="node.textRight + 14"
            :y1="node.y"
            :x2="node.x - RING_R"
            :y2="node.y"
            :stroke="color(node.active)"
            :stroke-width="STROKE_WIDTH"
            stroke-dasharray="4 4"
          />
        </template>
        <line
          v-else
          :x1="TRUNK_X"
          :y1="node.y"
          :x2="node.x - RING_R"
          :y2="node.y"
          :stroke="color(node.active)"
          :stroke-width="STROKE_WIDTH"
          stroke-dasharray="4 4"
        />
        <template
          v-if="node.id !== 'obs' && node.id !== 'chat-appearance' && node.id !== 'features'"
        >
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
        </template>
      </g>
    </svg>
    <div>
      <slot />
    </div>
  </div>
</template>
