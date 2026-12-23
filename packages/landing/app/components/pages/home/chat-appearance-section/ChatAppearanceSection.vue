<script setup lang="ts">
import { SlidersHorizontal, Sparkles } from 'lucide-vue-next'
</script>

<template>
  <section id="chat-appearance" class="relative overflow-hidden py-20 lg:py-28">
    <div class="pointer-events-none absolute top-8 left-8 h-16 w-16 lg:top-10 lg:left-14">
      <span class="appearance-wave appearance-wave-4" />
      <span class="appearance-wave appearance-wave-3" />
      <span class="appearance-wave appearance-wave-2" />
      <span class="appearance-wave appearance-wave-1" />
    </div>
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="max-w-2xl">
        <h2
          data-circuit-anchor
          class="reveal-item reveal-d1 text-2xl font-bold tracking-tight text-white sm:text-3xl lg:text-4xl"
        >
          Appearance
        </h2>
        <p class="reveal-item reveal-d2 mt-3 text-base leading-relaxed text-ink-muted">
          The app offers flexible chat customization, allowing you to add the settings you need
          directly to your workspace for quick and easy access.
        </p>
      </div>
      <div class="mt-10 grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="reveal-item reveal-d3 relative order-2 lg:order-1 lg:col-span-7">
          <div
            class="pointer-events-none absolute -inset-6 rounded-[2rem] bg-[radial-gradient(ellipse_at_center,rgba(139,92,246,0.16),transparent_68%)] blur-2xl"
          />
          <ChatAppearancePreview />
        </div>

        <div class="order-1 flex flex-col justify-between gap-6 lg:order-2 lg:col-span-5">
          <Accordion multiple :default-open="[0]">
            <div class="reveal-item reveal-d3">
              <AccordionItem
                :index="0"
                title="Clean header, pinnable toolbar"
                :icon="SlidersHorizontal"
              >
                <p class="text-xs leading-relaxed text-ink-muted">
                  Chat history, activities, whispers, filters, search, and chatters live inside the
                  ⋯ menu by default — pin only the ones you actually reach for during a stream.
                </p>
              </AccordionItem>
            </div>

            <div class="reveal-item reveal-d4">
              <AccordionItem :index="1" title="Live-updating display controls" :icon="Sparkles">
                <p class="text-xs leading-relaxed text-ink-muted">
                  Resize fonts with Ctrl + scroll, pick any bundled or system font, toggle color
                  stripes, avatars, badges, timestamps, and borders, or switch Modern &amp; Compact
                  on the fly.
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
.appearance-wave {
  position: absolute;
  border-radius: 9999px;
  border: 2px solid rgb(132 75 255 / 0.35);
  pointer-events: none;
}
.appearance-wave-1 {
  inset: 28%;
  opacity: 0.45;
}
.appearance-wave-2 {
  inset: -10%;
  opacity: 0.28;
}
.appearance-wave-3 {
  inset: -60%;
  opacity: 0.16;
}
.appearance-wave-4 {
  inset: -120%;
  opacity: 0.08;
}
</style>
