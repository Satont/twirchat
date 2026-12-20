<script setup lang="ts">
import { Search, Sparkles, Users } from 'lucide-vue-next'
</script>

<template>
  <section id="workspaces" class="border-b border-white/8 py-20 lg:py-28">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="flex flex-col justify-between gap-6 lg:col-span-5">
          <SectionHeader
            title="Workspaces & Accounts"
            description="Split panes with per-pane sender accounts. Read your connected Twitch, YouTube, Kick, and VK Video Live channels together in My channels, or arrange movable split panes and tabs."
          />

          <div class="grid flex-1 grid-rows-3 gap-3.5">
            <div
              class="flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-4 transition hover:border-brand/40"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                >
                  <Users class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">Multi-account per pane</h3>
              </div>
              <p class="mt-2 text-xs leading-relaxed text-ink-muted">
                Open the same chat in two panes and send as
                <code class="text-brand-soft">@pixelharbor</code> on the left and
                <code class="text-brand-soft">@harbormod</code> on the right.
              </p>
            </div>

            <div
              class="flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-4 transition hover:border-brand/40"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                >
                  <Sparkles class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">7TV, BTTV &amp; FFZ built in</h3>
              </div>
              <p class="mt-2 text-xs leading-relaxed text-ink-muted">
                Platform emotes, favorites, emote and command completion, replies, and 7TV name
                paints out of the box.
              </p>
            </div>

            <div
              class="flex flex-col justify-center rounded-2xl border border-white/8 bg-surface p-4 transition hover:border-brand/40"
            >
              <div class="flex items-center gap-2.5">
                <span
                  class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                >
                  <Search class="h-4 w-4" />
                </span>
                <h3 class="text-sm font-semibold text-white">Filters, search &amp; translation</h3>
              </div>
              <p class="mt-2 text-xs leading-relaxed text-ink-muted">
                Highlights, ignores, mention alerts, history export, and automatic message
                translation across open chats.
              </p>
            </div>
          </div>
        </div>

        <div class="lg:col-span-7">
          <WorkspacesSplitPreview />
        </div>
      </div>
    </div>
  </section>
</template>
