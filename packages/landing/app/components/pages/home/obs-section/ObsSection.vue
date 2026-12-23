<script setup lang="ts">
import { Radio, SlidersHorizontal, Zap } from 'lucide-vue-next'
</script>

<template>
  <section id="obs" class="relative overflow-hidden bg-surface/30 py-20 lg:py-28">
    <div class="pointer-events-none absolute top-8 right-8 h-16 w-16 lg:top-10 lg:right-14">
      <span class="obs-wave obs-wave-4" />
      <span class="obs-wave obs-wave-3" />
      <span class="obs-wave obs-wave-2" />
      <span class="obs-wave obs-wave-1" />
    </div>
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="max-w-2xl">
        <h2
          data-circuit-anchor
          class="reveal-item reveal-d1 text-2xl font-bold tracking-tight text-white sm:text-3xl lg:text-4xl"
        >
          Broadcast
        </h2>
        <p class="reveal-item reveal-d2 mt-3 text-base leading-relaxed text-ink-muted">
          Control OBS scenes, audio, and stream overlays directly over OBS WebSocket without
          installing extra plugins. Manage your broadcast and chat from one native window.
        </p>
      </div>
      <div class="mt-10 grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="reveal-item reveal-d3 relative order-2 lg:order-1 lg:col-span-7">
          <div
            class="pointer-events-none absolute -inset-6 rounded-[2rem] bg-[radial-gradient(ellipse_at_center,rgba(139,92,246,0.16),transparent_68%)] blur-2xl"
          />
          <ObsRemotePreview />
        </div>

        <div class="order-1 flex flex-col justify-between gap-6 lg:order-2 lg:col-span-5">
          <Accordion multiple :default-open="[0]">
            <div class="reveal-item reveal-d3">
              <AccordionItem
                :index="0"
                title="Scenes, sources &amp; audio mixer"
                :icon="SlidersHorizontal"
              >
                <p class="text-xs leading-relaxed text-ink-muted">
                  Switch scenes, toggle individual sources, adjust microphone and desktop audio
                  levels, and start or stop streaming and recording directly from TwirChat.
                </p>
              </AccordionItem>
            </div>

            <div class="reveal-item reveal-d4">
              <AccordionItem :index="1" title="Built-in local OBS chat overlay" :icon="Radio">
                <p class="text-xs leading-relaxed text-ink-muted">
                  Copy the ready-made browser source URL (<code
                    class="font-mono text-[11px] text-brand-soft"
                    >localhost:45823</code
                  >) to put live multi-platform chat straight onto your stream with zero external
                  hosting.
                </p>
              </AccordionItem>
            </div>

            <div class="reveal-item reveal-d5">
              <AccordionItem :index="2" title="Polls, predictions &amp; stream info" :icon="Zap">
                <p class="text-xs leading-relaxed text-ink-muted">
                  Run Twitch polls, predictions, and channel point rewards, and update your Twitch
                  or Kick stream titles and categories without opening a browser.
                </p>
              </AccordionItem>
            </div>
          </Accordion>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.obs-wave {
  position: absolute;
  border-radius: 9999px;
  border: 2px solid rgb(132 75 255 / 0.35);
  pointer-events: none;
}
.obs-wave-1 {
  inset: 28%;
  opacity: 0.45;
}
.obs-wave-2 {
  inset: -10%;
  opacity: 0.28;
}
.obs-wave-3 {
  inset: -60%;
  opacity: 0.16;
}
.obs-wave-4 {
  inset: -120%;
  opacity: 0.08;
}
</style>
