<script setup lang="ts">
import { Search, Sparkles, Users } from 'lucide-vue-next'
</script>

<template>
  <section id="workspaces" class="pt-10 pb-20 lg:pt-14 lg:pb-28">
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <SectionHeader
        title="Workspaces"
        description="View your connected channels together in the My channels tab, or organize them into movable split panes and tabs with a separate sender account per pane."
      />
      <div class="mt-10 grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="flex flex-col justify-between gap-6 lg:col-span-5">
          <Accordion multiple :default-open="[0]">
            <div class="reveal-item reveal-d3">
              <AccordionItem :index="0" title="Multi-account per pane" :icon="Users">
                <p class="text-xs leading-relaxed text-ink-muted">
                  Open the same chat in two panes and send as
                  <code class="text-brand-soft">@pixelharbor</code> on the left and
                  <code class="text-brand-soft">@harbormod</code> on the right.
                </p>
              </AccordionItem>
            </div>

            <div class="reveal-item reveal-d4">
              <AccordionItem :index="1" title="7TV, BTTV &amp; FFZ built in" :icon="Sparkles">
                <p class="text-xs leading-relaxed text-ink-muted">
                  Platform emotes, favorites, emote and command completion, replies, and 7TV name
                  paints out of the box.
                </p>
              </AccordionItem>
            </div>

            <div class="reveal-item reveal-d5">
              <AccordionItem :index="2" title="Filters, search &amp; translation" :icon="Search">
                <p class="text-xs leading-relaxed text-ink-muted">
                  Highlights, ignores, mention alerts, history export, and automatic message
                  translation across open chats.
                </p>
              </AccordionItem>
            </div>
          </Accordion>
        </div>

        <div class="reveal-item reveal-d3 relative h-[520px] sm:h-[580px] lg:col-span-7">
          <div
            class="pointer-events-none absolute -inset-6 rounded-[2rem] bg-[radial-gradient(ellipse_at_center,rgba(139,92,246,0.16),transparent_68%)] blur-2xl"
          />
          <WorkspacesSplitPreview />
        </div>
      </div>
    </div>
  </section>
</template>
