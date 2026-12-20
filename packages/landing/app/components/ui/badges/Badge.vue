<script setup lang="ts">
import { computed } from 'vue'

import { BADGE_BASE_CLASSES, BADGE_VARIANT_CLASSES } from './consts'
import type { BadgeProps } from './types'

const props = withDefaults(defineProps<BadgeProps>(), {
  variant: 'neutral',
  dot: false,
})

const current = computed(() => BADGE_VARIANT_CLASSES[props.variant])
</script>

<template>
  <span :class="[BADGE_BASE_CLASSES, current.wrap]">
    <span v-if="dot" :class="['h-1.5 w-1.5 rounded-full', current.dot]" />
    <slot />
  </span>
</template>
