<script setup lang="ts">
import { Download, Loader2 } from 'lucide-vue-next'

import { useDownloadCooldown } from '@/composables/app/useDownloadCooldown'
import { useDownloadSection } from '@/composables/pages/home/useDownloadSection'
import { DOWNLOAD_TARGETS } from '@/data/landing'

const { isCoolingDown, handleDownloadClick } = useDownloadCooldown()
const { activeArchOption, selectMacArch, selectedMacArch } = useDownloadSection()
</script>

<template>
  <section
    id="download"
    class="relative overflow-hidden border-t border-white/8 bg-black/20 py-20 lg:py-28"
  >
    <div class="pointer-events-none absolute top-8 right-8 h-16 w-16 lg:top-10 lg:right-14">
      <span class="download-wave download-wave-4" />
      <span class="download-wave download-wave-3" />
      <span class="download-wave download-wave-2" />
      <span class="download-wave download-wave-1" />
    </div>
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <SectionHeader
        title="Installation & Updates"
        description="Download TwirChat for your desktop. Free builds for Linux, Windows, and macOS with automatic in-app updates applied cleanly on restart."
        align="center"
      />

      <div class="mt-12 grid grid-cols-1 gap-5 lg:grid-cols-3">
        <Card
          v-for="(target, idx) in DOWNLOAD_TARGETS"
          :key="target.id"
          :class="['reveal-item flex flex-col justify-between', `reveal-d${idx + 3}`]"
        >
          <div>
            <div class="flex items-center justify-between gap-3">
              <div class="flex min-w-0 items-center gap-3">
                <span
                  class="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-white/10 bg-surface-elevated text-ink-secondary"
                >
                  <DownloadOsIcon :os="target.id" />
                </span>
                <div class="min-w-0">
                  <h3 class="text-base font-semibold text-white">{{ target.os }}</h3>
                  <p class="truncate text-xs text-ink-muted">
                    {{ activeArchOption(target)?.packageName ?? target.packageName }}
                  </p>
                </div>
              </div>

              <div
                v-if="target.archOptions"
                class="inline-flex shrink-0 items-center rounded-lg border border-white/8 bg-surface-elevated p-0.5"
                role="group"
                aria-label="macOS architecture"
              >
                <button
                  v-for="opt in target.archOptions"
                  :key="opt.id"
                  type="button"
                  :class="[
                    'cursor-pointer rounded-md px-2 py-1 text-[11px] font-medium transition-colors',
                    selectedMacArch === opt.id
                      ? 'bg-white/12 text-white'
                      : 'text-ink-muted hover:text-white',
                  ]"
                  @click="selectMacArch(opt.id)"
                >
                  {{ opt.label }}
                </button>
              </div>
            </div>

            <ul class="mt-5 space-y-2 border-t border-white/7 pt-4 text-xs text-ink-muted">
              <li v-for="req in target.requirements" :key="req" class="flex items-center gap-2">
                <span class="h-1 w-1 shrink-0 rounded-full bg-ink-subtle" />
                <span>{{ req }}</span>
              </li>
            </ul>
          </div>

          <div class="mt-6">
            <Button
              :href="activeArchOption(target)?.href ?? target.href"
              :disabled="isCoolingDown(target.id)"
              variant="primary"
              class="w-full"
              @click="
                handleDownloadClick(
                  $event,
                  target.id,
                  activeArchOption(target)?.href ?? target.href,
                )
              "
            >
              <Loader2 v-if="isCoolingDown(target.id)" class="h-4 w-4 shrink-0 animate-spin" />
              <Download v-else class="h-4 w-4 shrink-0" />
              <span>{{
                isCoolingDown(target.id)
                  ? 'Downloading...'
                  : (activeArchOption(target)?.ctaLabel ?? target.ctaLabel)
              }}</span>
            </Button>
          </div>
        </Card>
      </div>
    </div>
  </section>
</template>

<style scoped>
.download-wave {
  position: absolute;
  border-radius: 9999px;
  border: 2px solid rgb(132 75 255 / 0.35);
  pointer-events: none;
}
.download-wave-1 {
  inset: 28%;
  opacity: 0.45;
}
.download-wave-2 {
  inset: -10%;
  opacity: 0.28;
}
.download-wave-3 {
  inset: -60%;
  opacity: 0.16;
}
.download-wave-4 {
  inset: -120%;
  opacity: 0.08;
}
</style>
