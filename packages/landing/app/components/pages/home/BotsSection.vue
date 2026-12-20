<script setup lang="ts">
import { BOT_INTEGRATIONS } from '@/data/landing'
</script>

<template>
  <section id="bots" class="border-b border-white/8 py-20 lg:py-28">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="flex flex-col justify-between gap-6 lg:col-span-6">
          <SectionHeader
            title="Bot Integrations"
            description="Autocomplete live channel commands from Twir, JeetBot, Fossabot, Nightbot, PotatBotat, and Supibot directly inside the composer — no need to memorize prefixes or command names."
          />

          <div class="grid flex-1 grid-cols-1 gap-3 sm:grid-cols-2">
            <div
              v-for="(bot, idx) in BOT_INTEGRATIONS"
              :key="bot.id"
              :class="[
                'reveal-item flex items-start justify-between gap-3 rounded-2xl border border-white/8 bg-surface p-4',
                `reveal-d${Math.min(idx + 2, 6)}`,
              ]"
            >
              <div class="min-w-0">
                <div class="flex items-center gap-2">
                  <span :class="['h-2 w-2 shrink-0 rounded-full', bot.accentClass]" />
                  <span class="text-sm font-semibold text-white">{{ bot.name }}</span>
                </div>
                <p class="mt-1.5 text-xs leading-relaxed text-ink-muted">
                  {{ bot.description }}
                </p>
              </div>
              <Kbd class="shrink-0">{{ bot.prefix }}</Kbd>
            </div>
          </div>
        </div>
        <div class="reveal-item reveal-d3 lg:col-span-6">
          <BotAutocompletePreview />
        </div>
      </div>
    </div>
  </section>
</template>
