<script setup lang="ts">
import { Gift, ShieldCheck } from 'lucide-vue-next'
</script>

<template>
  <section id="moderation" class="border-b border-white/8 bg-surface/30 py-20 lg:py-28">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="order-2 lg:order-1 lg:col-span-7">
          <ModerationDonationsPreview />
        </div>

        <div class="order-1 flex flex-col justify-between gap-6 lg:order-2 lg:col-span-5">
          <SectionHeader
            title="Moderation & Donations"
            description="Moderate inline without leaving the chat. Handle busy raids calmly with inline Twitch AutoMod holds and native donation alerts right in your feed."
          />

          <div class="grid flex-1 grid-rows-2 gap-3.5">
            <div
              class="flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-5 transition hover:border-brand/40"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                >
                  <ShieldCheck class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">
                  Inline Twitch AutoMod &amp; actions
                </h3>
              </div>
              <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                Select Allow or Deny directly on held AutoMod rows without switching windows, plus
                delete, timeout, and ban tools across Twitch and Kick.
              </p>
            </div>

            <div
              class="flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-5 transition hover:border-brand/40"
            >
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2.5">
                  <span
                    class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-warning/30 bg-warning/12 text-warning"
                  >
                    <Gift class="h-4 w-4" />
                  </span>
                  <h3 class="text-sm font-semibold text-white">DonationAlerts &amp; DonatePay</h3>
                </div>
                <Badge variant="warning">Live alerts</Badge>
              </div>
              <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                Connect DonationAlerts or DonatePay in Settings to see tips alongside messages in My
                channels — and optionally share them with viewers using TwirChat.
              </p>
            </div>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>
