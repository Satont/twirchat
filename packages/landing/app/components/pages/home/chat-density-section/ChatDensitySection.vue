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

function iconFor(mode: ChatDensityMode) {
  return mode === 'standard' ? LayoutList : AlignJustify
}
</script>

<template>
  <section id="chat-density" class="relative overflow-hidden py-20 lg:py-28">
    <div class="pointer-events-none absolute top-10 right-10 h-16 w-16 lg:top-14 lg:right-16">
      <span class="layouts-wave layouts-wave-4" />
      <span class="layouts-wave layouts-wave-3" />
      <span class="layouts-wave layouts-wave-2" />
      <span class="layouts-wave layouts-wave-1" />
    </div>
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <SectionHeader
        title="Layouts"
        description="Switch instantly between spacious two-line messages and Chatterino-style single-line density. Pick the rhythm that fits your stream without restarting or losing scroll."
      />
      <div class="mt-10 grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="flex flex-col justify-between gap-6 lg:col-span-5">
          <div class="flex flex-col gap-3">
            <div
              v-for="(option, idx) in DENSITY_MODES"
              :key="option.id"
              :class="['reveal-item', `reveal-d${idx + 3}`]"
            >
              <AccordionItem
                :title="option.label"
                :subtitle="option.tagline"
                :meta="option.meta"
                :icon="iconFor(option.id)"
                :open="selectedMode === option.id"
                @toggle="onSelect(option.id)"
              >
                <p class="text-xs leading-relaxed text-ink-muted">
                  {{ option.description }}
                </p>
              </AccordionItem>
            </div>
          </div>
        </div>

        <div class="reveal-item reveal-d3 relative lg:col-span-7">
          <div
            class="pointer-events-none absolute -inset-6 rounded-[2rem] bg-[radial-gradient(ellipse_at_center,rgba(139,92,246,0.16),transparent_68%)] blur-2xl"
          />
          <ChatDensityPreview :mode="selectedMode" />
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.layouts-wave {
  position: absolute;
  border-radius: 9999px;
  border: 2px solid rgb(132 75 255 / 0.35);
  pointer-events: none;
}
.layouts-wave-1 {
  inset: 28%;
  opacity: 0.45;
}
.layouts-wave-2 {
  inset: -10%;
  opacity: 0.28;
}
.layouts-wave-3 {
  inset: -60%;
  opacity: 0.16;
}
.layouts-wave-4 {
  inset: -120%;
  opacity: 0.08;
}
</style>
