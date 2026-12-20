<script setup lang="ts">
import {
  Bell,
  Clock,
  Globe,
  Home,
  MessageSquare,
  Monitor,
  MoreVertical,
  Pause,
  Plus,
  Search,
  Settings,
  SlidersHorizontal,
  Smile,
  Users,
} from 'lucide-vue-next'
import { onUnmounted, ref, watch } from 'vue'

import { usePreviewVisibility } from '@/composables/app/usePreviewVisibility'

import { DENSITY_MESSAGES, STREAM_MESSAGES } from './consts'
import type { ChatDensityMode, DensityMessage } from './types'

defineProps<{
  mode: ChatDensityMode
}>()

const MAX_MESSAGES = 14
let nextUid = 1
let clockSec = 20 * 3600 + 42 * 60 + 20
let streamIdx = 0
let feedTimer: ReturnType<typeof setInterval> | null = null

function nextTime(): string {
  clockSec += 4
  const hh = String(Math.floor(clockSec / 3600) % 24).padStart(2, '0')
  const mm = String(Math.floor((clockSec % 3600) / 60)).padStart(2, '0')
  return `${hh}:${mm}:${String(clockSec % 60).padStart(2, '0')}`
}

function seedMessages(): DensityMessage[] {
  return DENSITY_MESSAGES.map((msg) => ({ ...msg, uid: nextUid++ }))
}

const rootRef = ref<HTMLElement | null>(null)
const messages = ref<DensityMessage[]>(seedMessages())
const isVisible = usePreviewVisibility(rootRef)

function pushNextMessage(): void {
  const item = STREAM_MESSAGES[streamIdx++ % STREAM_MESSAGES.length]
  if (!item) return
  const next = [...messages.value, { ...item, uid: nextUid++, time: nextTime() }]
  messages.value = next.length > MAX_MESSAGES ? next.slice(next.length - MAX_MESSAGES) : next
}

function stopFeed(): void {
  if (feedTimer === null) return
  clearInterval(feedTimer)
  feedTimer = null
}

function startFeed(): void {
  if (feedTimer !== null) return
  feedTimer = setInterval(pushNextMessage, 2600)
}

watch(isVisible, (active) => {
  if (active) startFeed()
  else stopFeed()
})

onUnmounted(stopFeed)
</script>

<template>
  <div
    ref="rootRef"
    class="flex h-full flex-col overflow-hidden rounded-2xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_24px_70px_-28px_rgba(0,0,0,0.9)] select-none [overflow-anchor:none]"
  >
    <!-- Top AppNavigation + ChannelTabBar -->
    <div
      class="flex h-10 shrink-0 items-center justify-between border-b border-[#2f2d39] bg-[#1c1b22] px-2.5"
    >
      <div class="flex items-center gap-1.5">
        <span
          class="inline-flex h-7 w-7 items-center justify-center rounded-md bg-[#2a2835] text-[#a78bfa]"
        >
          <MessageSquare class="h-3.5 w-3.5" />
        </span>
        <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
          <Globe class="h-3.5 w-3.5" />
        </span>
        <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
          <Settings class="h-3.5 w-3.5" />
        </span>
        <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
          <Monitor class="h-3.5 w-3.5" />
        </span>

        <div
          class="ml-1 flex h-10 items-center gap-1.5 border-b-2 border-[#a78bfa] bg-[#25232e] px-2.5 text-[11px] font-medium text-white"
        >
          <Home class="h-3.5 w-3.5 text-[#a78bfa]" />
          <span>My channels</span>
          <span class="font-mono text-[10px] text-[#9896a8]">128</span>
        </div>

        <Plus class="ml-1 h-3.5 w-3.5 text-[#9896a8]" />

        <div class="ml-1 hidden items-center gap-1.5 text-[11px] text-[#7b788b] sm:flex">
          <Search class="h-3 w-3" />
          <span>Search all</span>
        </div>
      </div>
    </div>

    <!-- Pane Subheader -->
    <div
      class="flex h-9 shrink-0 items-center justify-between border-b border-[#2f2d39] bg-[#191820] px-3"
    >
      <div class="flex items-center gap-2">
        <span class="text-[10px] font-semibold tracking-wider text-[#9896a8]">LIVE CHAT</span>
        <span
          class="inline-flex items-center gap-1.5 rounded-full border border-[#a78bfa]/40 bg-[#a78bfa]/15 px-2.5 py-0.5 text-[11px] font-medium text-[#e9e4ff]"
        >
          <span class="h-1.5 w-1.5 rounded-full bg-[#a78bfa]" />
          <span>pixelharbor</span>
        </span>
      </div>

      <div class="flex items-center gap-2 text-[#8d8a9c]">
        <span class="font-mono text-[10px] text-[#9896a8]">
          {{ mode === 'compact' ? 'Compact' : 'Standard' }}
        </span>
        <Clock class="hidden h-3 w-3 sm:block" />
        <SlidersHorizontal class="hidden h-3 w-3 sm:block" />
        <Search class="h-3 w-3" />
        <Bell class="h-3 w-3" />
        <Pause class="h-3 w-3" />
        <Users class="hidden h-3 w-3 sm:block" />
        <MoreVertical class="h-3 w-3" />
      </div>
    </div>

    <!-- Fixed-Height Bottom-Anchored Live Feed -->
    <div class="relative min-h-[380px] flex-1 overflow-hidden bg-[#17161c]">
      <div
        class="pointer-events-none absolute inset-x-0 top-0 z-10 h-5 bg-gradient-to-b from-[#17161c] to-transparent"
      />

      <!-- COMPACT MODE (1-to-1 GPUIX ChatMessage.tsx compact branch) -->
      <TransitionGroup
        v-if="mode === 'compact'"
        name="density-msg"
        tag="div"
        class="absolute inset-x-0 bottom-0 flex flex-col"
      >
        <div
          v-for="msg in messages"
          :key="`compact-${msg.uid}`"
          class="flex flex-wrap items-center border-t border-white/[0.045] px-3 py-1 text-[12px] leading-[1.35] first:border-t-0"
        >
          <span class="mr-1.5 shrink-0 font-mono text-[10.5px] text-[#9896a8]">
            {{ msg.time }}
          </span>
          <span
            class="mr-1.5 inline-flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-full text-[9px] font-bold"
            :style="{ backgroundColor: msg.avatarBg, color: msg.avatarText }"
          >
            {{ msg.initial }}
          </span>
          <span class="mr-1.5 inline-flex shrink-0 items-center">
            <svg
              v-if="msg.platform === 'twitch'"
              class="h-3 w-3 text-[#a970ff]"
              viewBox="0 0 24 24"
              fill="currentColor"
            >
              <path
                d="M4.3 3 3 6.3v13.4h4.5V22l2.3-2.3h3.6l6.6-6.6V3H4.3zm14.1 9.4-2.7 2.7h-4.5l-2.3 2.3v-2.3H6.2V4.8h12.2v7.6z"
              />
            </svg>
            <svg
              v-else-if="msg.platform === 'kick'"
              class="h-2.5 w-2.5 text-[#53fc18]"
              viewBox="0 0 24 24"
              fill="currentColor"
            >
              <path
                d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
              />
            </svg>
            <svg
              v-else-if="msg.platform === 'vkplay'"
              class="h-3 w-3 text-[#0077ff]"
              viewBox="0 0 24 24"
              fill="currentColor"
            >
              <circle cx="12" cy="12" r="10" />
            </svg>
            <svg v-else class="h-3 w-3 text-[#ff0033]" viewBox="0 0 24 24" fill="currentColor">
              <path
                d="M23.5 6.2a3 3 0 0 0-2.1-2.1C19.5 3.5 12 3.5 12 3.5s-7.5 0-9.4.6A3 3 0 0 0 .5 6.2 31.4 31.4 0 0 0 0 12a31.4 31.4 0 0 0 .5 5.8 3 3 0 0 0 2.1 2.1c1.9.6 9.4.6 9.4.6s7.5 0 9.4-.6a3 3 0 0 0 2.1-2.1A31.4 31.4 0 0 0 24 12a31.4 31.4 0 0 0-.5-5.8ZM9.6 15.6V8.4l6.3 3.6-6.3 3.6Z"
              />
            </svg>
          </span>
          <span
            v-if="msg.badge"
            :class="[
              'mr-1.5 shrink-0 rounded px-1 py-0 text-[9px] font-bold',
              msg.badge === 'MOD'
                ? 'bg-[#22c55e]/20 text-[#4ade80]'
                : msg.badge === 'VIP'
                  ? 'bg-[#e879f9]/20 text-[#f0abfc]'
                  : 'bg-[#a78bfa]/20 text-[#c4b5fd]',
            ]"
          >
            {{ msg.badge }}
          </span>
          <span class="mr-1.5 font-semibold" :style="{ color: msg.authorColor }">
            {{ msg.author }}:
          </span>
          <span class="text-[#ecebf1]">{{ msg.text }}</span>
        </div>
      </TransitionGroup>

      <!-- STANDARD MODE (1-to-1 GPUIX ChatMessage.tsx standard branch) -->
      <TransitionGroup
        v-else
        name="density-msg"
        tag="div"
        class="absolute inset-x-0 bottom-0 flex flex-col"
      >
        <div
          v-for="msg in messages"
          :key="`standard-${msg.uid}`"
          class="flex items-start gap-2.5 border-t border-white/[0.045] px-3.5 py-2 first:border-t-0"
        >
          <div class="mt-0.5 flex shrink-0 items-center gap-2">
            <span class="flex w-4 justify-center">
              <svg
                v-if="msg.platform === 'twitch'"
                class="h-3.5 w-3.5 text-[#a970ff]"
                viewBox="0 0 24 24"
                fill="currentColor"
              >
                <path
                  d="M4.3 3 3 6.3v13.4h4.5V22l2.3-2.3h3.6l6.6-6.6V3H4.3zm14.1 9.4-2.7 2.7h-4.5l-2.3 2.3v-2.3H6.2V4.8h12.2v7.6z"
                />
              </svg>
              <svg
                v-else-if="msg.platform === 'kick'"
                class="h-3 w-3 text-[#53fc18]"
                viewBox="0 0 24 24"
                fill="currentColor"
              >
                <path
                  d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
                />
              </svg>
              <svg
                v-else-if="msg.platform === 'vkplay'"
                class="h-3.5 w-3.5 text-[#0077ff]"
                viewBox="0 0 24 24"
                fill="currentColor"
              >
                <circle cx="12" cy="12" r="10" />
              </svg>
              <svg
                v-else
                class="h-3.5 w-3.5 text-[#ff0033]"
                viewBox="0 0 24 24"
                fill="currentColor"
              >
                <path
                  d="M23.5 6.2a3 3 0 0 0-2.1-2.1C19.5 3.5 12 3.5 12 3.5s-7.5 0-9.4.6A3 3 0 0 0 .5 6.2 31.4 31.4 0 0 0 0 12a31.4 31.4 0 0 0 .5 5.8 3 3 0 0 0 2.1 2.1c1.9.6 9.4.6 9.4.6s7.5 0 9.4-.6a3 3 0 0 0 2.1-2.1A31.4 31.4 0 0 0 24 12a31.4 31.4 0 0 0-.5-5.8ZM9.6 15.6V8.4l6.3 3.6-6.3 3.6Z"
                />
              </svg>
            </span>
            <span
              class="flex h-7 w-7 items-center justify-center rounded-full text-[11px] font-bold"
              :style="{ backgroundColor: msg.avatarBg, color: msg.avatarText }"
            >
              {{ msg.initial }}
            </span>
          </div>

          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1.5">
              <span
                v-if="msg.badge"
                :class="[
                  'rounded px-1 py-0 text-[9px] font-bold',
                  msg.badge === 'MOD'
                    ? 'bg-[#22c55e]/20 text-[#4ade80]'
                    : msg.badge === 'VIP'
                      ? 'bg-[#e879f9]/20 text-[#f0abfc]'
                      : 'bg-[#a78bfa]/20 text-[#c4b5fd]',
                ]"
              >
                {{ msg.badge }}
              </span>
              <span class="text-[12.5px] font-semibold" :style="{ color: msg.authorColor }">
                {{ msg.author }}
              </span>
              <span class="font-mono text-[10.5px] text-[#7b788b]">{{ msg.time }}</span>
            </div>
            <p class="mt-0.5 text-[12.5px] leading-snug text-[#ecebf1]">{{ msg.text }}</p>
          </div>
        </div>
      </TransitionGroup>
    </div>

    <!-- Bottom Composer -->
    <div class="shrink-0 border-t border-[#2f2d39] bg-[#191820] p-2">
      <div
        class="flex h-9 items-center gap-2 rounded-lg border border-[#2f2d39] bg-[#121116] px-2.5 text-xs text-[#7b788b]"
      >
        <span>Send a message...</span>
        <Smile class="ml-auto h-3.5 w-3.5 text-[#7b788b]" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.density-msg-enter-active {
  transition:
    opacity 0.22s ease-out,
    transform 0.22s ease-out;
}

.density-msg-enter-from {
  opacity: 0;
  transform: translateY(6px);
}
</style>
