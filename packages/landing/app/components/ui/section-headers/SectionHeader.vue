<script setup lang="ts">
import type { SectionHeaderProps } from './types'

withDefaults(defineProps<SectionHeaderProps>(), {
  eyebrow: undefined,
  description: undefined,
  align: 'left',
})
</script>

<template>
  <div :class="align === 'center' ? 'mx-auto max-w-2xl text-center' : 'max-w-2xl'">
    <div
      v-if="eyebrow"
      class="mb-3 inline-flex items-center gap-2 font-mono text-xs font-medium tracking-widest text-brand-soft uppercase"
    >
      <span class="h-1.5 w-1.5 rounded-full bg-brand" />
      <span>{{ eyebrow }}</span>
    </div>
    <h2
      class="reveal-item reveal-d1 text-2xl font-bold tracking-tight text-white sm:text-3xl lg:text-4xl"
    >
      {{ title }}
    </h2>
    <p
      v-if="description"
      class="reveal-item reveal-d2 mt-3 text-base leading-relaxed text-ink-muted"
    >
      {{ description }}
    </p>
  </div>
</template>
