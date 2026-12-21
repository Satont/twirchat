<script setup lang="ts">
import { ArrowUpRight, Download, Loader2 } from 'lucide-vue-next'

import { useDownloadCooldown } from '@/composables/app/useDownloadCooldown'

defineProps<{
  downloadHref: string
  downloadLabel: string
}>()

const { isCoolingDown, handleDownloadClick } = useDownloadCooldown()
</script>

<template>
  <section class="twir-hero-glow relative overflow-hidden border-b border-white/8">
    <div class="mx-auto max-w-7xl px-4 py-16 sm:px-6 lg:px-8 lg:py-24">
      <div class="grid grid-cols-1 items-center gap-12 lg:grid-cols-12 lg:gap-10">
        <div class="flex flex-col items-start text-left lg:col-span-7">
          <div class="reveal-item reveal-d1 flex flex-wrap items-center gap-2.5">
            <Badge variant="brand" dot>Desktop chat client</Badge>
          </div>
          <h1
            class="reveal-item reveal-d2 mt-6 max-w-2xl text-5xl font-bold tracking-tight text-white sm:text-6xl lg:text-[64px] lg:leading-[1.05]"
          >
            TwirChat
          </h1>
          <p
            class="reveal-item reveal-d3 mt-5 max-w-xl text-base leading-relaxed text-ink-muted sm:text-lg"
          >
            Fast desktop stream chat for Twitch, Kick, VK Video Live, and YouTube.
          </p>
          <div class="reveal-item reveal-d4 mt-7">
            <PlatformStrip />
          </div>
          <div class="reveal-item reveal-d5 mt-9 flex flex-col items-start gap-2.5">
            <Button
              :href="downloadHref"
              :disabled="isCoolingDown('hero')"
              variant="primary"
              size="lg"
              @click="handleDownloadClick($event, 'hero', downloadHref)"
            >
              <Loader2 v-if="isCoolingDown('hero')" class="h-4 w-4 animate-spin" />
              <Download v-else class="h-4 w-4" />
              <span>{{ isCoolingDown('hero') ? 'Starting download...' : downloadLabel }}</span>
            </Button>
            <a
              href="#download"
              class="inline-flex items-center gap-1 pl-0.5 text-xs font-medium text-ink-muted underline decoration-ink-muted/60 underline-offset-4 transition hover:text-white hover:decoration-white"
            >
              <span>All downloads</span>
              <ArrowUpRight class="h-3.5 w-3.5" />
            </a>
          </div>
        </div>
        <div class="reveal-item reveal-d4 lg:col-span-5">
          <HeroChatPreview />
        </div>
      </div>
    </div>
  </section>
</template>
