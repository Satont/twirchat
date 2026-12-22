<script setup lang="ts">
import { SlidersHorizontal, Sparkles } from 'lucide-vue-next'
</script>

<template>
  <section id="chat-appearance" class="py-20 lg:py-28">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="reveal-item reveal-d3 order-2 lg:order-1 lg:col-span-7">
          <ChatAppearancePreview />
        </div>

        <div class="order-1 flex flex-col justify-between gap-6 lg:order-2 lg:col-span-5">
          <div class="max-w-2xl">
            <div class="flex items-center gap-4">
              <h2
                data-circuit-anchor
                class="reveal-item reveal-d1 text-2xl font-bold tracking-tight text-white sm:text-3xl lg:text-4xl"
              >
                Appearance
              </h2>
              <span
                aria-hidden="true"
                class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full border-[1.5px] border-[#625B78] bg-canvas"
              >
                <span class="h-1.5 w-1.5 rounded-full bg-[#8B5CF6]" />
              </span>
            </div>
            <p class="reveal-item reveal-d2 mt-3 text-base leading-relaxed text-ink-muted">
              Keep the pane header minimal by default with secondary tools tucked into the ⋯ menu,
              or pin any button straight to the toolbar. Every display option previews live without
              restarting.
            </p>
          </div>

          <div class="grid flex-1 grid-rows-2 gap-3.5">
            <div
              class="reveal-item reveal-d3 flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-5"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                >
                  <SlidersHorizontal class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">Clean header, pinnable toolbar</h3>
              </div>
              <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                Chat history, activities, whispers, filters, search, and chatters live inside the ⋯
                menu by default — pin only the ones you actually reach for during a stream.
              </p>
            </div>

            <div
              class="reveal-item reveal-d4 flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-5"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                >
                  <Sparkles class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">Live-updating display controls</h3>
              </div>
              <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                Resize fonts with Ctrl + scroll, pick any bundled or system font, toggle color
                stripes, avatars, badges, timestamps, and borders, or switch Modern &amp; Compact on
                the fly.
              </p>
            </div>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>
