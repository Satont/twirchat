<script setup lang="ts">
import { BOT_INTEGRATIONS } from '@/data/landing'
</script>

<template>
  <section id="bots" class="relative overflow-hidden py-20 lg:py-28">
    <div class="pointer-events-none absolute top-8 left-8 h-16 w-16 lg:top-10 lg:left-14">
      <span class="bots-wave bots-wave-4" />
      <span class="bots-wave bots-wave-3" />
      <span class="bots-wave bots-wave-2" />
      <span class="bots-wave bots-wave-1" />
    </div>
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <SectionHeader
        title="Bots"
        description="Autocomplete live channel commands from Twir, JeetBot, Fossabot, Nightbot, PotatBotat, and Supibot directly inside the composer — no need to memorize prefixes or command names."
      />
      <div class="mt-10 grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="flex flex-col justify-between gap-6 lg:col-span-6">
          <div class="flex flex-wrap content-start gap-2.5">
            <div
              v-for="(bot, idx) in BOT_INTEGRATIONS"
              :key="bot.id"
              :class="[
                'reveal-item inline-flex items-center gap-2.5 rounded-full border border-white/8 bg-surface px-4 py-2.5',
                `reveal-d${Math.min(idx + 2, 6)}`,
              ]"
            >
              <span :class="['h-2 w-2 shrink-0 rounded-full', bot.accentClass]" />
              <span class="text-sm font-semibold text-white">{{ bot.name }}</span>
              <Kbd class="shrink-0">{{ bot.prefix }}</Kbd>
            </div>
          </div>
        </div>
        <div class="reveal-item reveal-d3 relative lg:col-span-6">
          <div
            class="pointer-events-none absolute -inset-6 rounded-[2rem] bg-[radial-gradient(ellipse_at_center,rgba(139,92,246,0.16),transparent_68%)] blur-2xl"
          />
          <BotAutocompletePreview />
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.bots-wave {
  position: absolute;
  border-radius: 9999px;
  border: 2px solid rgb(132 75 255 / 0.35);
  pointer-events: none;
}
.bots-wave-1 {
  inset: 28%;
  opacity: 0.45;
}
.bots-wave-2 {
  inset: -10%;
  opacity: 0.28;
}
.bots-wave-3 {
  inset: -60%;
  opacity: 0.16;
}
.bots-wave-4 {
  inset: -120%;
  opacity: 0.08;
}
</style>
