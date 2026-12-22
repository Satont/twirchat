<script setup lang="ts">
import { Download, Loader2 } from 'lucide-vue-next'
import { ref } from 'vue'

import { useDownloadCooldown } from '@/composables/app/useDownloadCooldown'
import { DOWNLOAD_TARGETS } from '@/data/landing'
import type { DownloadArchOption, DownloadTarget } from '@/data/landing'

const selectedMacArch = ref<'arm64' | 'x64'>('arm64')
const { isCoolingDown, handleDownloadClick } = useDownloadCooldown()

function selectMacArch(id: 'arm64' | 'x64'): void {
  selectedMacArch.value = id
}

function activeArchOption(target: DownloadTarget): DownloadArchOption | null {
  const options = target.archOptions
  if (!options?.length) return null
  return options.find((opt) => opt.id === selectedMacArch.value) ?? options[0] ?? null
}
</script>

<template>
  <section id="download" class="twir-subtle-grid border-t border-white/8 py-20 lg:py-28">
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
                  <svg
                    v-if="target.id === 'windows'"
                    class="h-4 w-4"
                    viewBox="0 0 24 24"
                    fill="currentColor"
                  >
                    <path
                      d="M0 3.449L9.75 2.1v9.451H0m10.949-9.602L24 0v11.4H10.949M0 12.6h9.75v9.451L0 20.699M10.949 12.6H24V24l-12.9-1.801"
                    />
                  </svg>
                  <svg
                    v-else-if="target.id === 'macos'"
                    class="h-4 w-4"
                    viewBox="0 0 24 24"
                    fill="currentColor"
                  >
                    <path
                      d="M18.71 19.5c-.83 1.24-1.71 2.45-3.05 2.47-1.34.03-1.77-.79-3.29-.79-1.53 0-2 .77-3.27.82-1.31.05-2.3-1.32-3.14-2.53C4.25 17 2.94 12.45 4.7 9.39c.87-1.52 2.43-2.48 4.12-2.51 1.28-.02 2.5.87 3.29.87.78 0 2.26-1.07 3.81-.91.65.03 2.47.26 3.64 1.98-.09.06-2.17 1.28-2.15 3.81.03 3.02 2.65 4.03 2.68 4.04-.03.07-.42 1.44-1.38 2.83M15.96 6.32c.64-.78 1.08-1.86.96-2.94-.93.04-2.06.62-2.72 1.4-.58.68-1.1 1.79-.96 2.84 1.04.08 2.08-.52 2.72-1.3"
                    />
                  </svg>
                  <svg
                    v-else
                    class="h-4 w-4"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                  >
                    <polyline points="4 17 10 11 4 5" />
                    <line x1="12" y1="19" x2="20" y2="19" />
                  </svg>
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
