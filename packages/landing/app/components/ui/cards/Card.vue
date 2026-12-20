<script setup lang="ts">
import { computed } from 'vue'

import { CARD_BASE_CLASSES, CARD_PADDING_CLASSES, CARD_VARIANT_CLASSES } from './consts'
import type { CardProps } from './types'

const props = withDefaults(defineProps<CardProps>(), {
  variant: 'default',
  padding: 'md',
})

const classes = computed(() => [
  CARD_BASE_CLASSES,
  CARD_VARIANT_CLASSES[props.variant],
  CARD_PADDING_CLASSES[props.padding],
])
</script>

<template>
  <div :class="classes">
    <slot />
  </div>
</template>
