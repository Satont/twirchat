<script setup lang="ts">
import {
  Bell,
  Globe,
  Home,
  MessageSquare,
  MoreVertical,
  Pause,
  Plus,
  Search,
  Send,
  Settings,
  Smile,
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
    class="flex h-full flex-col overflow-hidden rounded-2xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_30px_90px_-24px_rgba(0,0,0,0.95),0_10px_40px_-16px_rgba(93,88,245,0.2)] select-none [overflow-anchor:none]"
  >
    <!-- Top AppNavigation + ChannelTabBar -->
    <div
      class="flex h-10 shrink-0 items-center justify-between border-b border-[#2f2d39] bg-[#121116] px-2"
    >
      <div class="flex items-center gap-0.5">
        <div class="flex items-center gap-0.5 pr-1">
          <span
            class="inline-flex h-7 w-7 items-center justify-center rounded-md bg-[#a78bfa]/15 text-[#a78bfa]"
          >
            <MessageSquare class="h-4 w-4" />
          </span>
          <span
            class="relative inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]"
          >
            <Globe class="h-4 w-4" />
            <span
              class="absolute -top-0.5 -right-0.5 inline-flex h-[13px] min-w-3 items-center justify-center rounded-[7px] border border-[#121116] bg-[#25242d] px-0.5 text-[9px] leading-[11px] font-bold text-[#86efac]"
            >
              4
            </span>
          </span>
          <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
            <Settings class="h-4 w-4" />
          </span>
        </div>
        <span class="mx-1 h-4 w-px shrink-0 bg-white/15" />
        <span
          class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-[#c8c5d6]"
        >
          <Search class="h-3.5 w-3.5" />
        </span>

        <div
          class="mt-1.5 flex items-center gap-[5px] rounded-t-[6px] border-b-2 border-[#a78bfa] bg-[#a78bfa]/10 px-[9px] pt-[5px] pb-1 text-xs font-medium text-[#a78bfa]"
        >
          <Home class="h-[13px] w-[13px]" />
          <span>My channels</span>
        </div>

        <Plus class="ml-1 h-3.5 w-3.5 text-[#9896a8]" />
      </div>
    </div>

    <!-- Pane Subheader -->
    <div
      class="flex min-h-[34px] shrink-0 items-center justify-between border-b border-[#2f2d39] bg-[#17161c] py-1 pr-2 pl-2.5"
    >
      <div class="flex min-w-0 items-center gap-1.5 text-[11px]">
        <span class="truncate text-[#9896a8]">Satont</span>
        <span class="text-[#9896a8]/60">·</span>
        <span class="h-[7px] w-[7px] shrink-0 rounded-full bg-[#22c55e]" />
        <span class="font-semibold text-[#22c55e]">128</span>
        <span class="text-[#9896a8]">watching</span>
      </div>

      <div class="flex items-center gap-2 text-[#9896a8]">
        <Settings class="h-[13px] w-[13px]" />
        <Pause class="h-3.5 w-3.5" />
        <Bell class="h-3.5 w-3.5" />
        <MoreVertical class="h-3.5 w-3.5" />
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
          :class="[
            'flex flex-wrap items-center border-t border-white/[0.045] px-3 py-1 text-[12px] leading-[1.35] first:border-t-0',
            msg.platform === 'kick'
              ? 'border-l-2 border-l-[#53fc18]'
              : msg.platform === 'youtube'
                ? 'border-l-2 border-l-[#ff0033]'
                : msg.platform === 'vkplay'
                  ? 'border-l-2 border-l-[#0077ff]'
                  : 'border-l-2 border-l-[#9146ff]',
          ]"
        >
          <span class="mr-1.5 shrink-0 font-mono text-[10.5px] text-[#9896a8]">
            {{ msg.time }}
          </span>
          <ChatUserAvatar
            :name="msg.author"
            size-class="mr-1.5 inline-block h-[18px] w-[18px] align-text-bottom"
            :fallback-bg="msg.avatarBg"
            :fallback-text="msg.avatarText"
          />
          <ChatRoleBadge
            v-if="msg.badge"
            :role="msg.badge === 'MOD' ? 'mod' : msg.badge === 'VIP' ? 'vip' : 'sub'"
            :platform="msg.platform === 'kick' ? 'kick' : 'twitch'"
            class="mr-1.5"
          />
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
          :class="[
            'flex items-start gap-2.5 border-t border-white/[0.045] px-3.5 py-2 first:border-t-0',
            msg.platform === 'kick'
              ? 'border-l-2 border-l-[#53fc18]'
              : msg.platform === 'youtube'
                ? 'border-l-2 border-l-[#ff0033]'
                : msg.platform === 'vkplay'
                  ? 'border-l-2 border-l-[#0077ff]'
                  : 'border-l-2 border-l-[#9146ff]',
          ]"
        >
          <ChatUserAvatar
            :name="msg.author"
            size-class="mt-0.5 h-7 w-7"
            :fallback-bg="msg.avatarBg"
            :fallback-text="msg.avatarText"
          />

          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-1.5">
              <ChatRoleBadge
                v-if="msg.badge"
                :role="msg.badge === 'MOD' ? 'mod' : msg.badge === 'VIP' ? 'vip' : 'sub'"
                :platform="msg.platform === 'kick' ? 'kick' : 'twitch'"
              />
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

    <!-- Flat Full-Bleed Composer (1-to-1 GPUIX ChatInput) -->
    <div
      class="flex min-h-[38px] shrink-0 items-center gap-1.5 border-t border-[#2f2d39] bg-[#17161c] px-1.5 py-1 text-[13px] text-[#9896a8]/60"
    >
      <div class="flex shrink-0 items-center gap-0.5 border-r border-[#2f2d39] pr-[5px]">
        <span
          class="inline-flex h-7 w-6 items-center justify-center rounded-[5px] bg-[#53fc18]/[0.16]"
        >
          <svg class="h-3.5 w-3.5 shrink-0 text-[#53fc18]" viewBox="0 0 24 24" fill="currentColor">
            <path
              d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
            />
          </svg>
        </span>
        <span
          class="inline-flex h-7 w-6 items-center justify-center rounded-[5px] bg-[#9146ff]/[0.16]"
        >
          <svg class="h-3.5 w-3.5 shrink-0 text-[#9146ff]" viewBox="0 0 24 24" fill="currentColor">
            <path
              d="M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z"
            />
          </svg>
        </span>
      </div>
      <span class="flex-1 truncate">Send a message...</span>
      <span class="inline-flex h-7 w-7 shrink-0 items-center justify-center text-[#9896a8]">
        <Smile class="h-4 w-4" />
      </span>
      <span
        class="inline-flex h-7 w-7 shrink-0 items-center justify-center text-[#9896a8] opacity-45"
      >
        <Send class="h-[15px] w-[15px]" />
      </span>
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
