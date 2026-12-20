<script setup lang="ts">
import { AlignJustify, LayoutList } from 'lucide-vue-next'

import { DENSITY_MODES, type ChatDensityMode } from '@/components/app/chat-density-preview'

defineProps<{
  selectedMode: ChatDensityMode
}>()

const emit = defineEmits<{
  select: [mode: ChatDensityMode]
}>()

function onSelect(mode: ChatDensityMode): void {
  emit('select', mode)
}
</script>

<template>
  <section id="chat-density" class="border-b border-white/8 py-20 lg:py-28">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="flex flex-col justify-between gap-6 lg:col-span-5">
          <SectionHeader
            title="Standard & Compact Views"
            description="Switch instantly between spacious two-line messages and Chatterino-style single-line density. Pick the rhythm that fits your stream without restarting or losing scroll."
          />

          <div class="grid flex-1 grid-rows-2 gap-3.5">
            <button
              v-for="(option, idx) in DENSITY_MODES"
              :key="option.id"
              type="button"
              :class="[
                'reveal-item flex h-full w-full cursor-pointer flex-col justify-center rounded-2xl border p-5 text-left transition-colors duration-150',
                `reveal-d${idx + 3}`,
                selectedMode === option.id
                  ? 'border-brand bg-surface-elevated shadow-[0_0_0_1px_rgba(93,88,245,0.35)]'
                  : 'border-white/8 bg-surface hover:border-white/18 hover:bg-surface-elevated/70',
              ]"
              @click="onSelect(option.id)"
            >
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2.5">
                  <span
                    :class="[
                      'inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border',
                      selectedMode === option.id
                        ? 'border-brand/45 bg-brand/20 text-brand-soft'
                        : 'border-white/10 bg-white/5 text-ink-secondary',
                    ]"
                  >
                    <LayoutList v-if="option.id === 'standard'" class="h-4 w-4" />
                    <AlignJustify v-else class="h-4 w-4" />
                  </span>
                  <div>
                    <h3 class="text-sm font-semibold text-white">{{ option.label }}</h3>
                    <div class="text-[11px] text-ink-subtle">{{ option.tagline }}</div>
                  </div>
                </div>
                <span
                  class="shrink-0 rounded-md border border-white/10 bg-white/5 px-2 py-0.5 font-mono text-[10px] text-ink-muted"
                >
                  {{ option.meta }}
                </span>
              </div>
              <p class="mt-3 text-xs leading-relaxed text-ink-muted">
                {{ option.description }}
              </p>
            </button>
          </div>
        </div>

        <div class="reveal-item reveal-d3 lg:col-span-7">
          <ChatDensityPreview :mode="selectedMode" />
        </div>
      </div>
    </div>
  </section>
</template>
