<script setup lang="ts">
import { computed } from 'vue'

export type BadgeVariant =
  | 'brand'
  | 'neutral'
  | 'success'
  | 'warning'
  | 'danger'
  | 'twitch'
  | 'kick'
  | 'vkplay'
  | 'youtube'

interface Props {
  variant?: BadgeVariant
  dot?: boolean
}

const props = withDefaults(defineProps<Props>(), {
  variant: 'neutral',
  dot: false,
})

const VARIANT_CLASSES: Record<BadgeVariant, { wrap: string; dot: string }> = {
  brand: {
    wrap: 'bg-brand/14 text-brand-soft border-brand/40',
    dot: 'bg-brand',
  },
  neutral: {
    wrap: 'bg-surface-elevated text-ink-secondary border-white/[0.1]',
    dot: 'bg-ink-muted',
  },
  success: {
    wrap: 'bg-success/12 text-[#59f3a6] border-success/30',
    dot: 'bg-success',
  },
  warning: {
    wrap: 'bg-warning/12 text-[#ffd466] border-warning/30',
    dot: 'bg-warning',
  },
  danger: {
    wrap: 'bg-danger/14 text-[#ff8fa8] border-danger/35',
    dot: 'bg-danger',
  },
  twitch: {
    wrap: 'bg-twitch/15 text-[#c9a8ff] border-twitch/35',
    dot: 'bg-twitch',
  },
  kick: {
    wrap: 'bg-kick/12 text-kick border-kick/35',
    dot: 'bg-kick',
  },
  vkplay: {
    wrap: 'bg-vkplay/15 text-[#6eb4ff] border-vkplay/35',
    dot: 'bg-vkplay',
  },
  youtube: {
    wrap: 'bg-youtube/15 text-[#ff738a] border-youtube/35',
    dot: 'bg-youtube',
  },
}

const current = computed(() => VARIANT_CLASSES[props.variant])
</script>

<template>
  <span
    :class="[
      'inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-xs font-medium whitespace-nowrap',
      current.wrap,
    ]"
  >
    <span v-if="dot" :class="['h-1.5 w-1.5 rounded-full', current.dot]" />
    <slot />
  </span>
</template>
