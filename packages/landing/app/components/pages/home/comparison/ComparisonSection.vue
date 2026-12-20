<script setup lang="ts">
import { Check, Minus } from 'lucide-vue-next'

import { COMPARISON_CLIENTS, COMPARISON_ROWS } from './consts'
import type { ComparisonCell, ComparisonClient, ComparisonRow } from './types'

function getCell(row: ComparisonRow, clientId: ComparisonClient['id']): ComparisonCell {
  return row[clientId]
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
        class="mt-12 overflow-x-auto rounded-2xl border border-white/10 bg-surface shadow-[0_24px_70px_-28px_rgba(0,0,0,0.85)]"
      >
        <table class="w-full min-w-[720px] border-collapse text-left">
          <thead>
            <tr class="border-b border-white/10">
              <th
                scope="col"
                class="w-[36%] px-5 py-4 text-xs font-semibold tracking-wider text-ink-muted uppercase"
              >
                Feature
              </th>
              <th
                v-for="client in COMPARISON_CLIENTS"
                :key="client.id"
                scope="col"
                :class="[
                  'w-[16%] px-4 py-4 text-center align-bottom',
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
                  <span class="font-mono text-[10px] font-normal text-ink-subtle">
                    {{ client.subtitle }}
                  </span>
                </div>
              </th>
            </tr>
          </thead>

          <tbody class="divide-y divide-white/6 text-xs">
            <tr
              v-for="row in COMPARISON_ROWS"
              :key="row.feature"
              class="transition-colors hover:bg-white/[0.02]"
            >
              <th scope="row" class="px-5 py-3.5 font-medium text-ink-secondary">
                {{ row.feature }}
              </th>

              <td
                v-for="client in COMPARISON_CLIENTS"
                :key="client.id"
                :class="[
                  'px-4 py-3.5 text-center',
                  client.highlighted
                    ? 'border-x border-brand/30 bg-brand/[0.06]'
                    : 'border-l border-white/6',
                ]"
              >
                <div class="inline-flex items-center justify-center gap-1.5">
                  <template v-if="getCell(row, client.id).status === 'yes'">
                    <span
                      :class="[
                        'inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full',
                        client.highlighted
                          ? 'bg-success/20 text-success'
                          : 'bg-white/8 text-ink-secondary',
                      ]"
                    >
                      <Check class="h-3 w-3" />
                    </span>
                    <span
                      v-if="getCell(row, client.id).label"
                      :class="[
                        'text-[11px] font-medium',
                        client.highlighted ? 'text-white' : 'text-ink-secondary',
                      ]"
                    >
                      {{ getCell(row, client.id).label }}
                    </span>
                  </template>

                  <template v-else-if="getCell(row, client.id).status === 'partial'">
                    <span
                      class="rounded-md border border-white/10 bg-white/[0.04] px-2 py-0.5 text-[11px] text-ink-muted"
                    >
                      {{ getCell(row, client.id).label ?? 'Partial' }}
                    </span>
                  </template>

                  <template v-else>
                    <Minus class="h-3.5 w-3.5 text-ink-subtle/60" />
                  </template>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>
  </section>
</template>
