<script setup lang="ts">
import { computed } from 'vue'

export type CardVariant = 'default' | 'elevated' | 'interactive'
export type CardPadding = 'none' | 'sm' | 'md' | 'lg'

interface Props {
  variant?: CardVariant
  padding?: CardPadding
}

const props = withDefaults(defineProps<Props>(), {
  variant: 'default',
  padding: 'md',
})

const VARIANT_CLASSES: Record<CardVariant, string> = {
  default: 'bg-surface border-white/[0.08]',
  elevated: 'bg-surface-elevated border-white/[0.11]',
  interactive:
    'bg-surface border-white/[0.08] transition-colors duration-150 hover:border-brand/45 hover:bg-surface-elevated/80',
}

const PADDING_CLASSES: Record<CardPadding, string> = {
  none: 'p-0',
  sm: 'p-4',
  md: 'p-6',
  lg: 'p-8',
}

const classes = computed(() => [
  'rounded-2xl border',
  VARIANT_CLASSES[props.variant],
  PADDING_CLASSES[props.padding],
])
</script>

<template>
  <div :class="classes">
    <slot />
  </div>
</template>
