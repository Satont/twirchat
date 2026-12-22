<script setup lang="ts">
import { Feather, SlidersHorizontal, Smile } from 'lucide-vue-next'

import { HIGHLIGHTS } from './consts'
</script>

<template>
  <section class="border-b border-white/8 bg-surface/40 py-10">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="grid grid-cols-1 gap-6 md:grid-cols-3">
        <div
          v-for="(item, idx) in HIGHLIGHTS"
          :key="item.id"
          :class="[
            'reveal-item',
            idx > 0 ? 'md:border-l md:border-white/10 md:pl-6' : '',
            `reveal-d${idx + 1}`,
          ]"
        >
          <div class="flex items-center gap-3">
            <span
              class="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-xl border border-brand/30 bg-brand/12 text-brand-soft"
            >
              <Feather v-if="item.icon === 'feather'" class="h-4 w-4" />
              <SlidersHorizontal v-else-if="item.icon === 'sliders'" class="h-4 w-4" />
              <Smile v-else class="h-4 w-4" />
            </span>
            <h2 class="text-sm font-semibold uppercase tracking-wide text-white">
              {{ item.title }}
            </h2>
          </div>
          <p class="mt-2 text-xs leading-relaxed text-ink-muted">
            {{ item.description }}
          </p>
        </div>
      </div>
    </div>
  </section>
</template>
