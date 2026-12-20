<script setup lang="ts">
import { Cpu, Feather, Zap } from 'lucide-vue-next'

interface HighlightItem {
  id: string
  icon: 'feather' | 'cpu' | 'zap'
  title: string
  description: string
}

const HIGHLIGHTS: HighlightItem[] = [
  {
    id: 'memory',
    icon: 'feather',
    title: 'Light on RAM — no browser bloat',
    description:
      'Built as a true desktop app without bundling Chromium. Uses a fraction of the memory of browser tabs and Electron apps.',
  },
  {
    id: 'cpu',
    icon: 'cpu',
    title: 'Zero impact on games & OBS',
    description:
      'Stays quiet in the background so your frames and stream encoder keep all the CPU and GPU headroom they need.',
  },
  {
    id: 'fast',
    icon: 'zap',
    title: 'Instant launch & smooth scrolling',
    description:
      'Opens in a blink and stays responsive even when multiple high-traffic chats are flying at once.',
  },
]
</script>

<template>
  <section class="border-b border-white/8 bg-surface/40 py-10">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="grid grid-cols-1 gap-6 md:grid-cols-3">
        <div
          v-for="(item, idx) in HIGHLIGHTS"
          :key="item.id"
          :class="['reveal-item flex items-start gap-3.5', `reveal-d${idx + 1}`]"
        >
          <span
            class="mt-0.5 inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-xl border border-brand/30 bg-brand/12 text-brand-soft"
          >
            <Feather v-if="item.icon === 'feather'" class="h-4 w-4" />
            <Cpu v-else-if="item.icon === 'cpu'" class="h-4 w-4" />
            <Zap v-else class="h-4 w-4" />
          </span>
          <div class="min-w-0">
            <h2 class="text-sm font-semibold text-white">{{ item.title }}</h2>
            <p class="mt-1 text-xs leading-relaxed text-ink-muted">
              {{ item.description }}
            </p>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>
