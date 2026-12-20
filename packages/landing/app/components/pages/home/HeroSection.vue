<script setup lang="ts">
import { ArrowUpRight, Download } from 'lucide-vue-next'

defineProps<{
  downloadHref: string
  downloadLabel: string
}>()
</script>

<template>
  <section class="twir-hero-glow relative overflow-hidden border-b border-white/8">
    <div class="mx-auto max-w-7xl px-4 py-16 sm:px-6 lg:px-8 lg:py-24">
      <div class="grid grid-cols-1 items-center gap-12 lg:grid-cols-12 lg:gap-10">
        <div class="flex flex-col items-start text-left lg:col-span-7">
          <div class="flex flex-wrap items-center gap-2.5">
            <Badge variant="brand" dot>Native client</Badge>
          </div>
          <h1
            class="mt-6 max-w-2xl text-4xl font-bold tracking-tight text-white sm:text-5xl lg:text-[56px] lg:leading-[1.08]"
          >
            Read every stream chat like never before
          </h1>
          <p class="mt-6 max-w-xl text-base leading-relaxed text-ink-muted sm:text-lg">
            TwirChat is a free, GPU-accelerated desktop chat client for streamers, moderators, and
            viewers. Combine Twitch, Kick, VK Video Live, and YouTube in one fast window — with
            inline AutoMod, donations, 7TV emotes, and OBS Remote.
          </p>
          <div class="mt-7">
            <PlatformStrip />
          </div>
          <div class="mt-9 flex flex-col items-start gap-2.5">
            <Button :href="downloadHref" variant="primary" size="lg">
              <Download class="h-4 w-4" />
              <span>{{ downloadLabel }}</span>
            </Button>
            <a
              href="#download"
              class="inline-flex items-center gap-1 pl-0.5 text-xs font-medium text-ink-muted transition hover:text-white"
            >
              <span>All downloads</span>
              <ArrowUpRight class="h-3.5 w-3.5" />
            </a>
          </div>
        </div>
        <div class="lg:col-span-5">
          <HeroChatPreview />
        </div>
      </div>
    </div>
  </section>
</template>
