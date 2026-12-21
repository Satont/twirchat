<script setup lang="ts">
import { Check, Minus, X } from 'lucide-vue-next'

import { COMPARISON_CLIENTS, COMPARISON_ROWS } from './consts'
import type { ComparisonCell, ComparisonClient, ComparisonRow } from './types'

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
  <section id="compare" class="border-b border-white/8 py-20 lg:py-28">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <SectionHeader
        title="Why switch to TwirChat"
        description="Built with familiar Chatterino speed and shortcuts — plus native multi-platform feeds, OBS Remote, donations, bot autocomplete, and modern customization out of the box."
        align="center"
      />

      <div
        class="reveal-item reveal-d3 mt-12 overflow-x-auto rounded-2xl border border-white/10 bg-surface shadow-[0_24px_70px_-28px_rgba(0,0,0,0.85)]"
      >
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
                  <span class="font-mono text-[10px] font-normal whitespace-nowrap text-ink-subtle">
                    {{ client.subtitle }}
                  </span>
                </div>
              </th>
            </tr>
          </thead>

          <tbody class="divide-y divide-white/6 text-xs">
            <tr v-for="(row, rowIndex) in COMPARISON_ROWS" :key="row.title">
              <th scope="row" class="px-5 py-3.5 text-left">
                <div class="text-[13px] font-semibold text-white">{{ row.title }}</div>
                <div class="mt-0.5 text-[11px] font-normal text-ink-muted">
                  {{ row.description }}
                </div>
              </th>

              <td
                v-for="(client, clientIndex) in COMPARISON_CLIENTS"
                :key="client.id"
                :class="[
                  'px-4 py-3.5 text-center',
                  client.highlighted
                    ? 'border-x border-brand/30 bg-brand/[0.06]'
                    : 'border-l border-white/6',
                ]"
              >
                <div class="group relative inline-flex items-center justify-center">
                  <span
                    v-if="getCell(row, client.id).status === 'yes'"
                    tabindex="0"
                    :aria-label="getTooltip(getCell(row, client.id))"
                    :class="[
                      'inline-flex h-6 w-6 cursor-default items-center justify-center rounded-full border transition-transform group-hover:scale-110',
                      client.highlighted
                        ? 'border-success/35 bg-success/20 text-success'
                        : 'border-white/12 bg-white/8 text-ink-secondary',
                    ]"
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
  </section>
</template>
