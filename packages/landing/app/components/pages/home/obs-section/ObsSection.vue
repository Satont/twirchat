<script setup lang="ts">
import { Radio, SlidersHorizontal, Zap } from 'lucide-vue-next'
</script>

<template>
  <section id="obs" class="bg-surface/30 py-20 lg:py-28">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="reveal-item reveal-d3 order-2 lg:order-1 lg:col-span-7">
          <ObsRemotePreview />
        </div>

        <div class="order-1 flex flex-col justify-between gap-6 lg:order-2 lg:col-span-5">
          <div class="max-w-2xl">
            <div class="flex items-center gap-4">
              <h2
                data-circuit-anchor
                class="reveal-item reveal-d1 text-2xl font-bold tracking-tight text-white sm:text-3xl lg:text-4xl"
              >
                Broadcast
              </h2>
              <span
                aria-hidden="true"
                class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full border-[1.5px] border-[#625B78] bg-canvas"
              >
                <span class="h-1.5 w-1.5 rounded-full bg-[#8B5CF6]" />
              </span>
            </div>
            <p class="reveal-item reveal-d2 mt-3 text-base leading-relaxed text-ink-muted">
              Control OBS scenes, audio, and stream overlays directly over OBS WebSocket without
              installing extra plugins. Manage your broadcast and chat from one native window.
            </p>
          </div>

          <div class="grid flex-1 grid-rows-3 gap-3.5">
            <div
              class="reveal-item reveal-d3 flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-5"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                >
                  <SlidersHorizontal class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">Scenes, sources &amp; audio mixer</h3>
              </div>
              <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                Switch scenes, toggle individual sources, adjust microphone and desktop audio
                levels, and start or stop streaming and recording directly from TwirChat.
              </p>
            </div>

            <div
              class="reveal-item reveal-d4 flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-5"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-success/30 bg-success/12 text-success"
                >
                  <Radio class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">Built-in local OBS chat overlay</h3>
              </div>
              <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                Copy the ready-made browser source URL (<code
                  class="font-mono text-[11px] text-brand-soft"
                  >localhost:45823</code
                >) to put live multi-platform chat straight onto your stream with zero external
                hosting.
              </p>
            </div>

            <div
              class="reveal-item reveal-d5 flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-5"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-warning/30 bg-warning/12 text-warning"
                >
                  <Zap class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">
                  Polls, predictions &amp; stream info
                </h3>
              </div>
              <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                Run Twitch polls, predictions, and channel point rewards, and update your Twitch or
                Kick stream titles and categories without opening a browser.
              </p>
            </div>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>
