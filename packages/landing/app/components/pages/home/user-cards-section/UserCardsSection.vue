<script setup lang="ts">
import { Columns2, Users } from 'lucide-vue-next'
</script>

<template>
  <section id="user-cards" class="relative overflow-hidden py-20 lg:py-28">
    <div class="pointer-events-none absolute top-16 left-6 h-16 w-16 lg:top-20 lg:left-10">
      <span class="profile-wave profile-wave-4" />
      <span class="profile-wave profile-wave-3" />
      <span class="profile-wave profile-wave-2" />
      <span class="profile-wave profile-wave-1" />
    </div>
    <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
      <SectionHeader
        title="Profiles"
        description="You can open any user's profile to view their information, assign them a nickname, add a note, access the moderation panel, and view their message history in the current channel."
      />
      <div class="mt-10 grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
        <div class="flex flex-col justify-between gap-6 lg:col-span-5">
          <Accordion multiple :default-open="[0]">
            <div class="reveal-item reveal-d3">
              <AccordionItem :index="0" title="Profile, notes &amp; message history" :icon="Users">
                <p class="text-xs leading-relaxed text-ink-muted">
                  Review past messages in the channel, check account details, leave private
                  moderator notes, and trigger timeouts or bans right from the card.
                </p>
              </AccordionItem>
            </div>

            <div class="reveal-item reveal-d4">
              <AccordionItem :index="1" title="Pin over chat or pop out" :icon="Columns2">
                <p class="text-xs leading-relaxed text-ink-muted">
                  Keep important user cards pinned above your panes while moderating, or open them
                  in a dedicated native window alongside your chat.
                </p>
              </AccordionItem>
            </div>
          </Accordion>
        </div>

        <div class="reveal-item reveal-d3 relative lg:col-span-7">
          <div
            class="pointer-events-none absolute -inset-6 rounded-[2rem] bg-[radial-gradient(ellipse_at_center,rgba(139,92,246,0.16),transparent_68%)] blur-2xl"
          />
          <UserCardPreview />
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.profile-wave {
  position: absolute;
  border-radius: 9999px;
  border: 2px solid rgb(132 75 255 / 0.35);
  pointer-events: none;
}

.profile-wave-1 {
  inset: 28%;
  opacity: 0.45;
}

.profile-wave-2 {
  inset: -10%;
  opacity: 0.28;
}

.profile-wave-3 {
  inset: -60%;
  opacity: 0.16;
}

.profile-wave-4 {
  inset: -120%;
  opacity: 0.08;
}
</style>
