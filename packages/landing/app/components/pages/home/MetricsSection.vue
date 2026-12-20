<script setup lang="ts">
import { SPEC_METRICS } from '@/data/landing'
</script>

<template>
  <section class="border-b border-white/8 bg-surface/40">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div
        class="grid grid-cols-1 divide-y divide-white/8 sm:grid-cols-2 sm:divide-y-0 lg:grid-cols-4 lg:divide-x"
      >
        <div
          v-for="metric in SPEC_METRICS"
          :key="metric.label"
          class="py-7 sm:px-6 first:sm:pl-0 last:lg:pr-0"
        >
          <div class="font-mono text-xl font-bold text-white sm:text-2xl">
            {{ metric.value }}
          </div>
          <div class="mt-1 text-sm font-medium text-ink-secondary">{{ metric.label }}</div>
          <div class="mt-1 text-xs text-ink-subtle">{{ metric.detail }}</div>
        </div>
      </div>
    </div>
  </section>
</template>
