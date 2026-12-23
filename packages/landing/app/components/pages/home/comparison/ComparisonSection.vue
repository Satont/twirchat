<script setup lang="ts">
import { Check, ChevronDown, Minus, X } from 'lucide-vue-next'
import { ref } from 'vue'

import { COMPARISON_CLIENTS, COMPARISON_ROWS } from './consts'
import type { ComparisonCell, ComparisonClient, ComparisonRow } from './types'

const expanded = ref(false)

function getCell(row: ComparisonRow, clientId: ComparisonClient['id']): ComparisonCell {
  return row[clientId]
}

function getTooltip(cell: ComparisonCell): string {
  if (cell.label) return cell.label
  if (cell.status === 'yes') return 'Supported'
  if (cell.status === 'partial') return 'Partial support'
  return 'Not supported'
}
</script>

<template>
  <section id="compare" class="relative overflow-hidden py-20 lg:py-28">
    <div class="pointer-events-none absolute top-10 left-8 h-16 w-16 lg:top-14 lg:left-14">
      <span class="compare-wave compare-wave-4" />
      <span class="compare-wave compare-wave-3" />
      <span class="compare-wave compare-wave-2" />
      <span class="compare-wave compare-wave-1" />
    </div>
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <SectionHeader
        title="Comparison"
        description="Comparison with other popular clients."
        align="center"
      />

      <div class="reveal-item reveal-d3 relative mt-12">
        <div
          class="pointer-events-none absolute -inset-6 rounded-[2rem] bg-[radial-gradient(ellipse_at_center,rgba(139,92,246,0.12),transparent_70%)] blur-2xl"
        />
        <div
          :class="[
            'overflow-hidden rounded-2xl border border-white/10 bg-surface shadow-[0_24px_70px_-28px_rgba(0,0,0,0.85)] transition-[max-height] duration-800 ease-out',
            expanded ? 'max-h-[2200px]' : 'max-h-[440px]',
          ]"
        >
          <div class="overflow-x-auto">
            <table class="w-full min-w-[680px] border-collapse text-left">
              <thead>
                <tr class="border-b border-white/10">
                  <th
                    scope="col"
                    class="w-[44%] px-5 py-4 text-xs font-semibold tracking-wider text-ink-muted uppercase"
                  >
                    Feature
                  </th>
                  <th
                    v-for="client in COMPARISON_CLIENTS"
                    :key="client.id"
                    scope="col"
                    :class="[
                      'w-[14%] px-4 py-4 text-center align-middle',
                      client.highlighted
                        ? 'border-x border-brand/30 bg-brand/10'
                        : 'border-l border-white/6',
                    ]"
                  >
                    <div class="flex flex-col items-center gap-1">
                      <div class="flex items-center gap-1.5">
                        <TwirLogo v-if="client.highlighted" size-class="h-4 w-4" />
                        <span
                          :class="[
                            'text-sm font-semibold',
                            client.highlighted ? 'text-white' : 'text-ink-secondary',
                          ]"
                        >
                          {{ client.name }}
                        </span>
                      </div>
                      <span
                        class="font-mono text-[10px] font-normal whitespace-nowrap text-ink-subtle"
                      >
                        {{ client.subtitle }}
                      </span>
                    </div>
                  </th>
                </tr>
              </thead>

              <tbody class="divide-y divide-white/6 text-xs">
                <tr
                  v-for="(row, rowIndex) in COMPARISON_ROWS"
                  :key="row.title"
                  class="group/row transition-colors hover:bg-brand/[0.07]"
                >
                  <th
                    scope="row"
                    class="px-5 py-3.5 text-left transition-colors group-hover/row:border-brand/20 group-hover/row:bg-brand/[0.07]"
                  >
                    <div class="text-[13px] font-semibold text-white">{{ row.title }}</div>
                    <div class="mt-0.5 text-[11px] font-normal text-ink-muted">
                      {{ row.description }}
                    </div>
                  </th>

                  <td
                    v-for="(client, clientIndex) in COMPARISON_CLIENTS"
                    :key="client.id"
                    :class="[
                      'px-4 py-3.5 text-center transition-colors group-hover/row:border-brand/20',
                      client.highlighted
                        ? 'border-x border-brand/30 bg-brand/[0.06] group-hover/row:bg-brand/[0.12]'
                        : 'border-l border-white/6 group-hover/row:bg-brand/[0.07]',
                    ]"
                  >
                    <div class="group relative inline-flex items-center justify-center">
                      <span
                        v-if="getCell(row, client.id).status === 'yes'"
                        tabindex="0"
                        :aria-label="getTooltip(getCell(row, client.id))"
                        class="inline-flex h-6 w-6 cursor-default items-center justify-center rounded-full border border-success/35 bg-success/20 text-success transition-transform group-hover:scale-110"
                      >
                        <Check class="h-3.5 w-3.5" />
                      </span>

                      <span
                        v-else-if="getCell(row, client.id).status === 'partial'"
                        tabindex="0"
                        :aria-label="getTooltip(getCell(row, client.id))"
                        class="inline-flex h-6 w-6 cursor-default items-center justify-center rounded-full border border-amber-400/30 bg-amber-400/15 text-amber-400 transition-transform group-hover:scale-110"
                      >
                        <Minus class="h-3.5 w-3.5" />
                      </span>

                      <span
                        v-else
                        tabindex="0"
                        :aria-label="getTooltip(getCell(row, client.id))"
                        class="inline-flex h-6 w-6 cursor-default items-center justify-center rounded-full border border-white/8 bg-white/[0.04] text-ink-subtle/70 transition-transform group-hover:scale-110"
                      >
                        <X class="h-3 w-3" />
                      </span>

                      <span
                        role="tooltip"
                        :class="[
                          'invisible pointer-events-none absolute z-20 rounded-lg border border-white/12 bg-[#141319] px-2.5 py-1 text-[11px] font-medium whitespace-nowrap text-white opacity-0 shadow-lg transition-opacity duration-150 group-focus-within:visible group-focus-within:opacity-100 group-hover:visible group-hover:opacity-100',
                          clientIndex === COMPARISON_CLIENTS.length - 1
                            ? 'right-0'
                            : 'left-1/2 -translate-x-1/2',
                          rowIndex === 0 ? 'top-full mt-2' : 'bottom-full mb-2',
                        ]"
                      >
                        {{ getTooltip(getCell(row, client.id)) }}
                      </span>
                    </div>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>

        <Transition
          enter-active-class="transition-opacity duration-500 ease-out"
          enter-from-class="opacity-0"
          enter-to-class="opacity-100"
          leave-active-class="transition-opacity duration-400 ease-in"
          leave-from-class="opacity-100"
          leave-to-class="opacity-0"
        >
          <div v-if="!expanded" class="absolute inset-x-0 bottom-0">
            <div
              class="pointer-events-none h-40 rounded-b-2xl bg-gradient-to-t from-canvas via-canvas/85 to-transparent backdrop-blur-[1.5px]"
            />
            <div class="absolute inset-x-0 bottom-5 flex justify-center">
              <button
                type="button"
                aria-label="Show full comparison"
                class="inline-flex h-11 w-11 cursor-pointer items-center justify-center rounded-full border border-white/10 bg-surface/90 text-white shadow-lg backdrop-blur-sm transition hover:bg-white/10"
                @click="expanded = true"
              >
                <ChevronDown class="h-5 w-5" />
              </button>
            </div>
          </div>
        </Transition>
      </div>
    </div>
  </section>
</template>

<style scoped>
.compare-wave {
  position: absolute;
  border-radius: 9999px;
  border: 2px solid rgb(132 75 255 / 0.35);
  pointer-events: none;
}
.compare-wave-1 {
  inset: 28%;
  opacity: 0.45;
}
.compare-wave-2 {
  inset: -10%;
  opacity: 0.28;
}
.compare-wave-3 {
  inset: -60%;
  opacity: 0.16;
}
.compare-wave-4 {
  inset: -120%;
  opacity: 0.08;
}
</style>
