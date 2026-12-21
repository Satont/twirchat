<script setup lang="ts">
import { computed } from 'vue'

import { BUTTON_BASE_CLASSES, BUTTON_SIZE_CLASSES, BUTTON_VARIANT_CLASSES } from './consts'
import type { ButtonProps } from './types'

const props = withDefaults(defineProps<ButtonProps>(), {
  variant: 'primary',
  size: 'md',
  href: undefined,
  target: undefined,
  type: 'button',
  disabled: false,
})

const classes = computed(() => [
  BUTTON_BASE_CLASSES,
  BUTTON_VARIANT_CLASSES[props.variant],
  BUTTON_SIZE_CLASSES[props.size],
  props.disabled ? 'pointer-events-none opacity-60' : '',
])

function onAnchorClick(event: MouseEvent): void {
  if (props.disabled) {
    event.preventDefault()
  }
}
</script>

<template>
  <a
    v-if="href"
    :href="href"
    :target="target"
    :rel="target === '_blank' ? 'noopener noreferrer' : undefined"
    :aria-disabled="disabled || undefined"
    :tabindex="disabled ? -1 : undefined"
    :class="classes"
    @click="onAnchorClick"
  >
    <slot />
  </a>
  <button v-else :type="type" :disabled="disabled" :class="classes">
    <slot />
  </button>
</template>
