<script setup lang="ts">
import { DIVIDER_ORIENTATION_CLASSES } from './consts'
import type { DividerOrientation } from './types'

withDefaults(
  defineProps<{
    orientation?: DividerOrientation
  }>(),
  {
    orientation: 'vertical',
  },
)
</script>

<template>
  <span
    aria-hidden="true"
    class="shrink-0 bg-white/12"
    :class="DIVIDER_ORIENTATION_CLASSES[orientation]"
  />
</template>
