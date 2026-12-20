<script setup lang="ts">
import { Columns2, Users } from 'lucide-vue-next'
</script>

<template>
  <section id="user-cards" class="border-b border-white/8 py-20 lg:py-28">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="flex flex-col justify-between gap-6 lg:col-span-5">
          <SectionHeader
            title="User Cards & Chat History"
            description="Click any username to inspect their profile, moderation status, private notes, and full channel message history — without losing your place in chat."
          />

          <div class="grid flex-1 grid-rows-2 gap-3.5">
            <div
              class="reveal-item reveal-d3 flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-5"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                >
                  <Users class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">
                  Profile, notes &amp; message history
                </h3>
              </div>
              <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                Review past messages in the channel, check account details, leave private moderator
                notes, and trigger timeouts or bans right from the card.
              </p>
            </div>

            <div
              class="reveal-item reveal-d4 flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-5"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                >
                  <Columns2 class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">Pin over chat or pop out</h3>
              </div>
              <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                Keep important user cards pinned above your panes while moderating, or open them in
                a dedicated native window alongside your chat.
              </p>
            </div>
          </div>
        </div>

        <div class="reveal-item reveal-d3 lg:col-span-7">
          <UserCardPreview />
        </div>
      </div>
    </div>
  </section>
</template>
