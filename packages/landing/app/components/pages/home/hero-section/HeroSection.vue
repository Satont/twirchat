<script setup lang="ts">
import { ArrowUpRight, Download, Loader2 } from 'lucide-vue-next'

import { OS_OPTIONS } from '@/components/pages/home/consts'
import { useDownloadCooldown } from '@/composables/app/useDownloadCooldown'
import type { OsId } from '@/data/landing'

defineProps<{
  downloadHref: string
  downloadLabel: string
  selectedOs: OsId | null
}>()

const emit = defineEmits<{
  selectOs: [os: OsId]
}>()

const { isCoolingDown, handleDownloadClick } = useDownloadCooldown()

function onSelectOs(os: OsId): void {
  emit('selectOs', os)
}
</script>

<template>
  <section class="twir-hero-glow relative overflow-hidden border-b border-white/8">
    <div class="mx-auto max-w-7xl px-4 py-16 sm:px-6 lg:px-8 lg:py-24">
      <div class="grid grid-cols-1 items-center gap-12 lg:grid-cols-12 lg:gap-10">
        <div
          class="flex flex-col items-center text-center lg:col-span-7 lg:items-start lg:text-left"
        >
          <h1
            class="mx-auto mt-6 max-w-2xl text-[72px] font-bold leading-[0.92] tracking-[0.04em] text-white min-[400px]:text-[96px] sm:text-[120px] lg:mx-0"
          >
            <span class="flex items-center gap-[0.2em]">
              <span
                class="hero-title-word [text-shadow:0_2px_0_rgba(0,0,0,0.85),0_10px_30px_rgba(0,0,0,0.6)]"
                >Twir</span
              >
              <span
                class="hero-title-word hero-title-icon relative mb-10 inline-flex items-center justify-center"
              >
                <span class="hero-wave hero-wave-far" />
                <span class="hero-wave hero-wave-outer" />
                <span class="hero-wave hero-wave-middle" />
                <span class="hero-wave hero-wave-inner" />
                <TwirLogo size-class="relative h-[0.82em] w-[0.82em]" />
              </span>
            </span>
            <span
              class="hero-title-word hero-title-chat block bg-linear-to-b from-white to-black bg-clip-text pl-[0.9em] text-transparent min-[400px]:pl-[1.4em] sm:pl-[1.8em]"
            >
              Chat
            </span>
          </h1>
          <p
            class="mx-auto mt-5 max-w-xl text-lg leading-relaxed font-medium text-ink-muted sm:text-xl lg:mx-0 lg:pl-4"
          >
            <span class="hero-line hero-line-1 block"
              >A chat client designed for conversations</span
            >
            <span class="hero-line hero-line-2 block">on streams across popular platforms.</span>
          </p>
          <div class="reveal-item reveal-d4 mt-7 flex w-fit max-w-full flex-col gap-9">
            <PlatformStrip />
            <div class="flex w-full flex-col items-center gap-2.5 lg:items-start">
              <Button
                :href="downloadHref"
                :disabled="isCoolingDown('hero')"
                variant="primary"
                size="lg"
                class="w-full"
                @click="handleDownloadClick($event, 'hero', downloadHref)"
              >
                <Loader2 v-if="isCoolingDown('hero')" class="h-4 w-4 animate-spin" />
                <Download v-else class="h-4 w-4" />
                <span>{{ isCoolingDown('hero') ? 'Downloading...' : downloadLabel }}</span>
              </Button>
              <div class="flex w-full items-start justify-between gap-3">
                <div
                  class="inline-flex items-center gap-2 rounded-lg border border-white/10 bg-white/5 p-1"
                >
                  <template v-for="(option, index) in OS_OPTIONS" :key="option.id">
                    <Divider v-if="index > 0" />
                    <button
                      type="button"
                      class="cursor-pointer rounded-md px-3 py-1.5 text-xs font-medium transition"
                      :class="
                        selectedOs === option.id
                          ? 'bg-brand/25 text-white ring-1 ring-brand/60'
                          : 'text-ink-muted hover:bg-white/6 hover:text-white'
                      "
                      @click="onSelectOs(option.id)"
                    >
                      {{ option.label }}
                    </button>
                  </template>
                </div>
                <a
                  href="#download"
                  class="inline-flex items-center gap-1 pt-0.5 pr-0.5 text-xs font-medium text-ink-muted underline decoration-ink-muted/60 underline-offset-4 transition hover:text-white hover:decoration-white"
                >
                  <span>All downloads</span>
                  <ArrowUpRight class="h-3.5 w-3.5" />
                </a>
              </div>
            </div>
          </div>
        </div>
        <div class="reveal-item reveal-d4 lg:col-span-5">
          <HeroChatPreview />
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.hero-wave {
  position: absolute;
  border-radius: 9999px;
  border: 3px solid rgb(132 75 255 / 0.35);
  pointer-events: none;
}

.hero-wave-inner {
  inset: -55%;
  opacity: 0.42;
}

.hero-wave-middle {
  inset: -130%;
  opacity: 0.24;
}

.hero-wave-outer {
  inset: -220%;
  opacity: 0.12;
}

.hero-wave-far {
  inset: -320%;
  opacity: 0.08;
}

.hero-title-word,
.hero-line {
  opacity: 0;
  animation: hero-fade-up 1.2s ease forwards;
}

.hero-title-icon {
  animation-delay: 0.15s;
}

.hero-title-chat {
  animation-delay: 0.7s;
}

.hero-line-1 {
  animation-delay: 1.4s;
}

.hero-line-2 {
  animation-delay: 1.9s;
}

@keyframes hero-fade-up {
  from {
    opacity: 0;
    transform: translateY(12px);
  }

  to {
    opacity: 1;
    transform: translateY(0);
  }
}

@media (prefers-reduced-motion: reduce) {
  .hero-title-word,
  .hero-line {
    animation: none;
    opacity: 1;
    transform: none;
  }
}
</style>
