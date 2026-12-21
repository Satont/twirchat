<script setup lang="ts">
import { THEME_PRESETS } from '@/data/landing'
import type { ThemePreset } from '@/data/landing'

defineProps<{
  activeThemePreset: ThemePreset | undefined
  selectedThemeId: string
}>()

const emit = defineEmits<{
  select: [id: string]
}>()

function onSelect(id: string): void {
  emit('select', id)
}
</script>

<template>
  <section id="themes" class="border-b border-white/8 bg-surface/30 py-20 lg:py-28">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <SectionHeader
        title="Appearance & Themes"
        description="Built-in presets or your own 5-color palette. Try Default Dark, Dusk, Catppuccin, Everforest, Gruvbox, and Daybreak — or switch to Custom and watch colors preview live as you type."
      />

      <div class="mt-10 grid grid-cols-1 items-stretch gap-6 lg:grid-cols-12">
        <div class="reveal-item reveal-d3 min-w-0 lg:col-span-8">
          <div
            class="aspect-[16/10] overflow-hidden rounded-2xl border border-white/10 bg-[#0D0D12] p-2"
          >
            <ThemeLivePreview v-if="activeThemePreset" :preset="activeThemePreset" />
          </div>
        </div>

        <div class="grid min-w-0 grid-rows-6 gap-2.5 lg:col-span-4">
          <button
            v-for="(preset, idx) in THEME_PRESETS"
            :key="preset.id"
            type="button"
            :class="[
              'reveal-item flex h-full w-full min-w-0 cursor-pointer items-center rounded-2xl border px-4 py-3 text-left transition-colors duration-150',
              `reveal-d${Math.min(idx + 1, 6)}`,
              selectedThemeId === preset.id
                ? 'border-brand bg-surface-elevated shadow-[0_0_0_1px_rgba(93,88,245,0.35)]'
                : 'border-white/8 bg-surface hover:border-white/18 hover:bg-surface-elevated/70',
            ]"
            @click="onSelect(preset.id)"
          >
            <div class="flex w-full min-w-0 items-center justify-between gap-3">
              <div class="min-w-0">
                <div class="text-sm font-semibold text-white">{{ preset.name }}</div>
                <div class="truncate text-xs text-ink-muted">{{ preset.subtitle }}</div>
              </div>
              <div class="flex shrink-0 items-center gap-1">
                <span
                  v-for="(hex, key) in preset.colors"
                  :key="key"
                  class="h-5 w-5 rounded-full border border-white/15"
                  :style="{ backgroundColor: hex }"
                  :title="`${key}: ${hex}`"
                />
              </div>
            </div>
          </button>
        </div>
      </div>
    </div>
  </section>
</template>
