<script setup lang="ts">
import {
  AlertTriangle,
  Bell,
  Globe,
  Home,
  MessageSquare,
  MoreVertical,
  Pause,
  Play,
  Plus,
  Reply,
  Search,
  Send,
  Settings,
  Smile,
} from 'lucide-vue-next'
import { computed, nextTick, onUnmounted, ref, watch, type ComponentPublicInstance } from 'vue'

import { usePreviewVisibility } from '@/composables/app/usePreviewVisibility'

import { BASE_SECONDS, EMOTES, KICK_SCRIPT, MAX_VISIBLE, MY_CHANNELS_SCRIPT } from './consts'
import { ActiveTab, PlatformKind } from './types'
import type {
  ChatFeedAutoMod,
  ChatFeedDonation,
  ChatFeedItem,
  ChatFeedMessage,
  EmoteDef,
  FeedTemplate,
  MessagePart,
} from './types'

function formatClock(totalSeconds: number): string {
  const secs = totalSeconds % 86400
  const hh = String(Math.floor(secs / 3600)).padStart(2, '0')
  const mm = String(Math.floor((secs % 3600) / 60)).padStart(2, '0')
  const ss = String(secs % 60).padStart(2, '0')
  return `${hh}:${mm}:${ss}`
}

let nextUid = 1
let clockSec = BASE_SECONDS

function materialize(template: FeedTemplate, timeOverride?: string): ChatFeedItem {
  const uid = nextUid++
  const time = timeOverride ?? formatClock(clockSec)
  if (!timeOverride) clockSec += 4

  if (template.kind === 'automod') {
    return { ...template, uid, time, decision: 'pending' }
  }
  return { ...template, uid, time }
}

const windowRef = ref<HTMLElement | null>(null)
const tabMyChannelsRef = ref<HTMLElement | null>(null)
const tabKickRef = ref<HTMLElement | null>(null)
const kickTargetBtnRef = ref<HTMLElement | null>(null)
const twitchTargetBtnRef = ref<HTMLElement | null>(null)
const smileBtnRef = ref<HTMLElement | null>(null)
const emoteTileRefs = ref<Record<string, HTMLElement | null>>({})

function setEmoteTileRef(id: string, el: Element | ComponentPublicInstance | null): void {
  if (el instanceof HTMLElement) {
    emoteTileRefs.value[id] = el
  } else {
    emoteTileRefs.value[id] = null
  }
}

const {
  app: { baseURL },
} = useRuntimeConfig()

function emoteSrc(emote: EmoteDef): string {
  return `${baseURL}images/emotes/${emote.file}`
}

const activeTab = ref<ActiveTab>(ActiveTab.MyChannels)
const myChannelsItems = ref<ChatFeedItem[]>(
  MY_CHANNELS_SCRIPT.slice(0, 6).map((t) => materialize(t)),
)
const kickItems = ref<ChatFeedItem[]>(KICK_SCRIPT.slice(0, 6).map((t) => materialize(t)))

const paused = ref(false)
const sendToKick = ref(true)
const sendToTwitch = ref(true)
const composerText = ref('')
const composerEmote = ref<EmoteDef | null>(null)
const isTyping = ref(false)
const sendPulse = ref(false)
const emotePickerOpen = ref(false)
const hoveredEmoteId = ref<string | null>(null)
const cursorVisible = ref(false)
const cursorX = ref(240)
const cursorY = ref(240)
const cursorClicking = ref(false)
const rippleActive = ref(false)

const visibleItems = computed(() =>
  activeTab.value === ActiveTab.MyChannels ? myChannelsItems.value : kickItems.value,
)

let myChannelsCursor = 6
let kickCursor = 6
let feedTimerId: ReturnType<typeof setInterval> | null = null
let runGeneration = 0
let disposed = false

function appendToTab(tab: ActiveTab, item: ChatFeedItem): void {
  const target = tab === ActiveTab.MyChannels ? myChannelsItems : kickItems
  const updated = [...target.value, item]
  target.value =
    updated.length > MAX_VISIBLE ? updated.slice(updated.length - MAX_VISIBLE) : updated
}

function isRunning(gen: number): boolean {
  return !disposed && gen === runGeneration
}

function waitMs(ms: number, gen: number): Promise<boolean> {
  return new Promise((resolve) => {
    const start = Date.now()
    const check = (): void => {
      if (!isRunning(gen)) {
        resolve(false)
        return
      }
      if (paused.value) {
        setTimeout(check, 180)
        return
      }
      const elapsed = Date.now() - start
      if (elapsed >= ms) {
        resolve(true)
        return
      }
      setTimeout(check, Math.min(80, ms - elapsed))
    }
    setTimeout(check, Math.min(80, ms))
  })
}

function moveCursorTo(el: HTMLElement | null): void {
  const container = windowRef.value
  if (!container || !el) return
  const cRect = container.getBoundingClientRect()
  const eRect = el.getBoundingClientRect()
  cursorX.value = Math.round(eRect.left - cRect.left + eRect.width * 0.55)
  cursorY.value = Math.round(eRect.top - cRect.top + eRect.height * 0.55)
  cursorVisible.value = true
}

async function clickCursor(gen: number): Promise<boolean> {
  cursorClicking.value = true
  rippleActive.value = true
  if (!(await waitMs(140, gen))) return false
  cursorClicking.value = false
  if (!(await waitMs(220, gen))) return false
  rippleActive.value = false
  return true
}

async function typeLine(text: string, gen: number): Promise<boolean> {
  isTyping.value = true
  composerText.value = ''
  const chars = Array.from(text)
  const typeNext = async (index: number): Promise<boolean> => {
    if (index >= chars.length) return true
    if (!isRunning(gen)) return false
    composerText.value = chars.slice(0, index + 1).join('')
    const ch = chars[index] ?? ''
    const delay = ch === ' ' ? 68 : ch === '.' || ch === '!' ? 110 : 44
    if (!(await waitMs(delay, gen))) return false
    return typeNext(index + 1)
  }
  return typeNext(0)
}

const MENTION_PATTERN = /(@[A-Za-z0-9_]+)/g

function parseTextWithMentions(text: string): MessagePart[] {
  return text
    .split(MENTION_PATTERN)
    .filter((segment) => segment.length > 0)
    .map((segment) =>
      segment.startsWith('@') ? { text: segment, kind: 'mention' } : { text: segment },
    )
}

function createSentMessage(
  platform: PlatformKind.Kick | PlatformKind.Twitch,
  parts: MessagePart[],
  timeOverride?: string,
): ChatFeedItem {
  const isKick = platform === PlatformKind.Kick
  return materialize(
    {
      kind: 'message',
      platform,
      initial: 'S',
      avatarBg: isKick ? '#bae6fd' : '#99f6e4',
      avatarText: isKick ? '#0c4a6e' : '#134e4a',
      author: 'Satont',
      authorColor: isKick ? '#7dd3fc' : '#5eead4',
      parts,
    },
    timeOverride,
  )
}

function getComposerTargets(tab: ActiveTab): Array<PlatformKind.Kick | PlatformKind.Twitch> {
  if (tab === ActiveTab.Kick) return [PlatformKind.Kick]
  const targets: Array<PlatformKind.Kick | PlatformKind.Twitch> = []
  if (sendToTwitch.value) targets.push(PlatformKind.Twitch)
  if (sendToKick.value) targets.push(PlatformKind.Kick)
  return targets.length > 0 ? targets : [PlatformKind.Twitch]
}

async function sendComposer(tab: ActiveTab, gen: number): Promise<boolean> {
  const parts: MessagePart[] = composerText.value
    ? parseTextWithMentions(composerEmote.value ? `${composerText.value} ` : composerText.value)
    : []
  if (composerEmote.value) {
    parts.push({ text: composerEmote.value.name, kind: 'emote', emote: composerEmote.value })
  }
  if (parts.length === 0) return true

  const sentTime = formatClock(clockSec)
  clockSec += 4
  for (const platform of getComposerTargets(tab)) {
    appendToTab(tab, createSentMessage(platform, parts, sentTime))
  }
  composerText.value = ''
  composerEmote.value = null
  isTyping.value = false
  sendPulse.value = true
  if (!(await waitMs(280, gen))) return false
  sendPulse.value = false
  return true
}

function togglePlatformTarget(platform: PlatformKind.Kick | PlatformKind.Twitch): void {
  if (platform === PlatformKind.Kick) {
    if (sendToKick.value && !sendToTwitch.value) return
    sendToKick.value = !sendToKick.value
  } else {
    if (sendToTwitch.value && !sendToKick.value) return
    sendToTwitch.value = !sendToTwitch.value
  }
}

async function toggleTargetWithCursor(
  platform: PlatformKind.Kick | PlatformKind.Twitch,
  gen: number,
): Promise<boolean> {
  const targetEl =
    platform === PlatformKind.Kick ? kickTargetBtnRef.value : twitchTargetBtnRef.value
  moveCursorTo(targetEl)
  if (!(await waitMs(650, gen))) return false
  if (!(await clickCursor(gen))) return false
  togglePlatformTarget(platform)
  if (!(await waitMs(420, gen))) return false
  cursorVisible.value = false
  return true
}

async function pickEmoteWithCursor(emoteId: string, gen: number): Promise<boolean> {
  const emote = EMOTES.find((item) => item.id === emoteId)
  if (!emote) return true

  moveCursorTo(smileBtnRef.value)
  if (!(await waitMs(650, gen))) return false
  if (!(await clickCursor(gen))) return false

  emotePickerOpen.value = true
  await nextTick()
  if (!(await waitMs(260, gen))) return false

  const tile = emoteTileRefs.value[emote.id] ?? null
  moveCursorTo(tile)
  if (!(await waitMs(560, gen))) return false
  hoveredEmoteId.value = emote.id
  if (!(await waitMs(200, gen))) return false
  if (!(await clickCursor(gen))) return false

  composerEmote.value = emote
  hoveredEmoteId.value = null
  emotePickerOpen.value = false
  if (!(await waitMs(260, gen))) return false
  cursorVisible.value = false
  return true
}

async function switchTabWithCursor(targetTab: ActiveTab, gen: number): Promise<boolean> {
  const targetEl = targetTab === ActiveTab.Kick ? tabKickRef.value : tabMyChannelsRef.value
  moveCursorTo(targetEl)
  if (!(await waitMs(680, gen))) return false
  if (!(await clickCursor(gen))) return false
  activeTab.value = targetTab
  if (!(await waitMs(380, gen))) return false
  cursorVisible.value = false
  return true
}

async function runDemoLoop(gen: number): Promise<void> {
  const cycles: Array<{
    tab: ActiveTab
    text: string
    emoteId: string | null
    targets?: { kick: boolean; twitch: boolean }
  }> = [
    {
      tab: ActiveTab.MyChannels,
      text: 'Shipping the new update tonight!',
      emoteId: 'catwow',
      targets: { kick: true, twitch: true },
    },
    {
      tab: ActiveTab.MyChannels,
      text: 'Thanks for the tip @Lanxre — awesome!',
      emoteId: 'peeposhake',
      targets: { kick: false, twitch: true },
    },
    {
      tab: ActiveTab.Kick,
      text: 'Jumping into Kick — live chat is synced!',
      emoteId: null,
    },
    {
      tab: ActiveTab.Kick,
      text: 'Zero frame drops on Kick, lets gooo',
      emoteId: 'popcat',
    },
  ]

  let index = 0
  if (!(await waitMs(1200, gen))) return

  const runStep = async (): Promise<void> => {
    if (!isRunning(gen)) return
    const step = cycles[index % cycles.length]
    index += 1
    if (!step) return

    if (activeTab.value !== step.tab) {
      if (!(await switchTabWithCursor(step.tab, gen))) return
      if (!(await waitMs(600, gen))) return
    }

    if (step.targets) {
      if (sendToKick.value !== step.targets.kick) {
        if (!(await toggleTargetWithCursor(PlatformKind.Kick, gen))) return
        if (!(await waitMs(320, gen))) return
      }
      if (sendToTwitch.value !== step.targets.twitch) {
        if (!(await toggleTargetWithCursor(PlatformKind.Twitch, gen))) return
        if (!(await waitMs(320, gen))) return
      }
    }

    if (!(await typeLine(step.text, gen))) return
    if (step.emoteId) {
      if (!(await pickEmoteWithCursor(step.emoteId, gen))) return
    } else {
      if (!(await waitMs(320, gen))) return
    }

    if (!(await sendComposer(step.tab, gen))) return
    if (!(await waitMs(2200, gen))) return
    await runStep()
  }

  await runStep()
}

function selectTabManual(tab: ActiveTab): void {
  runGeneration += 1
  emotePickerOpen.value = false
  hoveredEmoteId.value = null
  cursorVisible.value = false
  isTyping.value = false
  composerText.value = ''
  composerEmote.value = null
  activeTab.value = tab
}

function pushBackgroundMessage(): void {
  if (paused.value) return
  const tab = activeTab.value
  const tpl =
    tab === ActiveTab.MyChannels
      ? MY_CHANNELS_SCRIPT[myChannelsCursor++ % MY_CHANNELS_SCRIPT.length]
      : KICK_SCRIPT[kickCursor++ % KICK_SCRIPT.length]

  if (tpl) {
    appendToTab(tab, materialize(tpl))
  }
}

function decideAutoMod(uid: number, decision: 'allowed' | 'denied'): void {
  myChannelsItems.value = myChannelsItems.value.map((entry) => {
    if (entry.uid === uid && entry.kind === 'automod') {
      return Object.assign({}, entry, { decision })
    }
    return entry
  })
}

const isVisible = usePreviewVisibility(windowRef)

function stopAnimations(): void {
  runGeneration += 1
  if (feedTimerId !== null) {
    clearInterval(feedTimerId)
    feedTimerId = null
  }
  emotePickerOpen.value = false
  hoveredEmoteId.value = null
  cursorVisible.value = false
  cursorClicking.value = false
  rippleActive.value = false
  isTyping.value = false
  composerText.value = ''
  composerEmote.value = null
}

function startAnimations(): void {
  if (disposed || feedTimerId !== null) return
  feedTimerId = setInterval(pushBackgroundMessage, 2500)
  runDemoLoop(runGeneration).catch(() => {})
}

watch(isVisible, (active) => {
  if (active) {
    startAnimations()
  } else {
    stopAnimations()
  }
})

onUnmounted(() => {
  disposed = true
  stopAnimations()
})
</script>

<template>
  <div
    class="relative mx-auto w-full max-w-[460px] select-none lg:mr-0 lg:ml-auto"
    aria-label="TwirChat desktop single-pane preview"
    @mouseenter="paused = true"
    @mouseleave="paused = false"
  >
    <div
      class="pointer-events-none absolute -inset-4 -z-10 rounded-[24px] bg-gradient-to-b from-brand/25 via-brand-blue/10 to-transparent blur-2xl"
    />
    <div
      ref="windowRef"
      class="relative overflow-hidden rounded-xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_28px_80px_-20px_rgba(0,0,0,0.95)] [overflow-anchor:none]"
    >
      <div
        class="demo-cursor pointer-events-none absolute top-0 left-0 z-30"
        :style="{
          transform: `translate3d(${cursorX}px, ${cursorY}px, 0)`,
          opacity: cursorVisible ? 1 : 0,
        }"
        aria-hidden="true"
      >
        <span
          v-if="rippleActive"
          class="cursor-ripple absolute -top-2.5 -left-2.5 h-6 w-6 rounded-full border-2"
          :class="activeTab === ActiveTab.Kick ? 'border-[#53fc18]' : 'border-[#a78bfa]'"
        />
        <svg
          class="h-5 w-5 drop-shadow-[0_3px_6px_rgba(0,0,0,0.75)] transition-transform duration-100"
          :class="cursorClicking ? 'scale-90' : 'scale-100'"
          viewBox="0 0 24 24"
          fill="none"
        >
          <path
            d="M4.5 2.5L19.5 11.2L12.6 13.1L9.6 19.8L4.5 2.5Z"
            fill="#111116"
            stroke="#FFFFFF"
            stroke-width="1.7"
            stroke-linejoin="round"
          />
        </svg>
      </div>
      <div
        class="flex h-10 items-center justify-between border-b border-[#2f2d39] bg-[#121116] px-2"
      >
        <div class="flex min-w-0 items-center gap-0.5">
          <div class="flex items-center gap-0.5 pr-1">
            <span
              class="inline-flex h-7 w-7 items-center justify-center rounded-md bg-[#a78bfa]/15 text-white"
            >
              <MessageSquare class="h-4 w-4 text-[#a78bfa]" />
            </span>
            <span
              class="relative inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]"
            >
              <Globe class="h-4 w-4" />
              <span
                class="absolute -top-0.5 -right-0.5 inline-flex h-[13px] min-w-[12px] items-center justify-center rounded-[7px] border border-[#121116] bg-[#25242d] px-0.5 text-[9px] leading-[11px] font-bold text-[#86efac]"
              >
                4
              </span>
            </span>
            <span
              class="hidden h-7 w-7 items-center justify-center rounded-md text-[#9896a8] sm:inline-flex"
            >
              <Settings class="h-4 w-4" />
            </span>
          </div>
          <span class="mx-1 h-4 w-px shrink-0 bg-white/15" />
          <span
            class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-[#c8c5d6]"
          >
            <Search class="h-3.5 w-3.5" />
          </span>
          <button
            ref="tabMyChannelsRef"
            type="button"
            :class="[
              'mt-1.5 flex cursor-pointer items-center gap-[5px] rounded-t-[6px] border-b-2 px-[9px] pt-[5px] pb-[4px] text-xs font-medium transition-colors',
              activeTab === ActiveTab.MyChannels
                ? 'border-[#a78bfa] bg-[#a78bfa]/10 text-[#a78bfa]'
                : 'border-transparent text-[#9896a8] hover:bg-white/[0.09] hover:text-[#ecebf1]',
            ]"
            @click="selectTabManual(ActiveTab.MyChannels)"
          >
            <Home class="h-[13px] w-[13px] shrink-0" />
            <span class="truncate">My channels</span>
          </button>
          <button
            ref="tabKickRef"
            type="button"
            :class="[
              'relative mt-1.5 flex cursor-pointer items-center gap-[5px] rounded-t-[6px] border-b-2 px-[9px] pt-[5px] pb-[4px] text-xs font-medium transition-colors',
              activeTab === ActiveTab.Kick
                ? 'border-[#53fc18] bg-[#53fc18]/10 text-[#53fc18]'
                : 'border-transparent text-[#9896a8] hover:bg-white/[0.09] hover:text-[#ecebf1]',
            ]"
            @click="selectTabManual(ActiveTab.Kick)"
          >
            <span class="absolute top-[3px] left-[2px] h-[5px] w-[5px] rounded-full bg-[#53fc18]" />
            <span class="truncate">satont</span>
          </button>

          <span class="inline-flex h-7 w-6 items-center justify-center text-white/45">
            <Plus class="h-3.5 w-3.5" />
          </span>
        </div>
      </div>
      <div
        class="flex min-h-[34px] shrink-0 items-center justify-between gap-2 border-b border-[#2f2d39] bg-[#17161c] py-1 pr-2 pl-2.5"
      >
        <div
          v-if="activeTab === ActiveTab.MyChannels"
          class="flex min-w-0 items-center gap-1.5 text-[11px]"
        >
          <span class="truncate text-[#9896a8]">Satont</span>
          <span class="text-[#9896a8]/60">·</span>
          <span class="h-[7px] w-[7px] shrink-0 rounded-full bg-[#22c55e]" />
          <span class="font-semibold text-[#22c55e]">128</span>
          <span class="text-[#9896a8]">watching</span>
        </div>

        <div v-else class="flex min-w-0 items-center gap-1.5 text-[11px]">
          <span class="h-[7px] w-[7px] shrink-0 rounded-full bg-[#22c55e]" />
          <span class="text-[#9896a8]/60">·</span>
          <span class="font-semibold text-[#22c55e]">386</span>
          <span class="text-[#9896a8]/60">·</span>
          <span class="truncate text-[#9896a8]">Just Chatting</span>
        </div>

        <div class="flex shrink-0 items-center gap-2 text-[#9896a8]">
          <Settings v-if="activeTab === ActiveTab.MyChannels" class="h-[13px] w-[13px]" />
          <button
            type="button"
            class="inline-flex cursor-pointer items-center justify-center transition hover:text-white"
            :aria-label="paused ? 'Resume live chat' : 'Pause live chat'"
            @click="paused = !paused"
          >
            <Play v-if="paused" class="h-3.5 w-3.5 text-[#a78bfa]" />
            <Pause v-else class="h-3.5 w-3.5" />
          </button>
          <Bell class="h-3.5 w-3.5" />
          <MoreVertical class="h-3.5 w-3.5" />
        </div>
      </div>
      <div class="relative h-[420px] overflow-hidden">
        <div
          class="pointer-events-none absolute inset-x-0 top-0 z-10 h-6 bg-gradient-to-b from-[#17161c] to-transparent"
        />

        <TransitionGroup
          name="chat-msg"
          tag="div"
          class="absolute inset-x-0 bottom-0 flex flex-col"
        >
          <div
            v-for="entry in visibleItems"
            :key="entry.uid"
            class="shrink-0 border-t border-white/4.5 first:border-t-0"
          >
            <div
              v-if="entry.kind === 'announcement'"
              class="border border-[#1e69ff]/65 bg-[#1e69ff]/20"
            >
              <div class="flex items-center gap-1.5 px-3 pt-1.5">
                <svg
                  class="h-3 w-3 shrink-0 text-[#60a5fa]"
                  viewBox="0 0 24 24"
                  fill="currentColor"
                >
                  <path
                    d="M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z"
                  />
                </svg>
                <span class="text-[12.5px] font-bold text-[#ecebf1]">Announcement</span>
              </div>
              <div class="flex items-start gap-2.5 px-3 py-2">
                <ChatUserAvatar
                  :name="entry.author"
                  size-class="mt-0.5 h-7 w-7"
                  :fallback-bg="entry.avatarBg"
                  :fallback-text="entry.avatarText"
                />
                <div class="min-w-0 flex-1">
                  <div class="flex items-baseline gap-1.5">
                    <span class="text-[13px] font-semibold" :style="{ color: entry.authorColor }">
                      {{ entry.author }}
                    </span>
                    <span class="text-[11px] text-[#9896a8]">{{ entry.time }}</span>
                  </div>
                  <p class="mt-0.5 text-[13px] leading-[1.4] text-[#ecebf1]">{{ entry.text }}</p>
                </div>
              </div>
            </div>
            <div v-else-if="entry.kind === 'automod'" class="bg-[#f59e0b]/7 px-3 py-2">
              <div class="flex flex-wrap items-center justify-between gap-2 text-[12px]">
                <div class="flex min-w-0 items-center gap-1.5">
                  <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-[#f59e0b]" />
                  <span class="font-semibold text-[#ecebf1]">AutoMod:</span>
                  <span class="truncate text-[#9896a8]">
                    {{
                      entry.decision === 'pending'
                        ? entry.reason
                        : entry.decision === 'allowed'
                          ? 'Allowed in chat.'
                          : 'Denied and removed.'
                    }}
                  </span>
                </div>
                <div
                  v-if="entry.decision === 'pending'"
                  class="flex shrink-0 items-center gap-1.5 text-[11.5px] font-bold text-[#a78bfa]"
                >
                  <button
                    type="button"
                    class="cursor-pointer transition hover:opacity-80"
                    @click="decideAutoMod(entry.uid, 'allowed')"
                  >
                    Allow
                  </button>
                  <span class="text-[#9896a8]">·</span>
                  <button
                    type="button"
                    class="cursor-pointer transition hover:opacity-80"
                    @click="decideAutoMod(entry.uid, 'denied')"
                  >
                    Deny
                  </button>
                </div>
              </div>
              <div
                class="mt-1.5 flex items-baseline gap-1.5 border-l-2 pl-2 text-[12.5px]"
                :class="
                  entry.decision === 'allowed'
                    ? 'border-[#22c55e]'
                    : entry.decision === 'denied'
                      ? 'border-[#ef4444]'
                      : 'border-[#f59e0b]'
                "
              >
                <span class="text-[10.5px] text-[#9896a8]">{{ entry.time }}</span>
                <span class="text-[#ecebf1]">{{ entry.author }}: {{ entry.text }}</span>
              </div>
            </div>
            <div
              v-else-if="entry.kind === 'donation'"
              class="flex items-start gap-2 bg-[#1c1b22] px-3 py-2"
            >
              <span
                class="mt-0.5 inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px] bg-[#191919]"
              >
                <svg
                  class="h-4 w-4 shrink-0"
                  viewBox="0 0 69 80"
                  fill="none"
                  xmlns="http://www.w3.org/2000/svg"
                  aria-label="DonationAlerts"
                >
                  <defs>
                    <linearGradient
                      :id="`da-grad-${entry.uid}`"
                      x1="87.2%"
                      y1="0%"
                      x2="12.8%"
                      y2="100%"
                    >
                      <stop stop-color="#F59C07" offset="0%" />
                      <stop stop-color="#F57507" offset="100%" />
                    </linearGradient>
                  </defs>
                  <path
                    :fill="`url(#da-grad-${entry.uid})`"
                    fill-rule="nonzero"
                    d="M34.8586103,46.5882227 L29.4383109,46.5882227 C29.1227896,46.5896404 28.8214241,46.4709816 28.6091788,46.2617625 C28.3969336,46.0525435 28.2937566,45.7724279 28.325313,45.4910942 L28.8039021,40.6038855 C28.8504221,40.0844231 29.3353656,39.684617 29.9168999,39.6862871 L35.3371993,39.6862871 C35.6527206,39.6848694 35.9540862,39.8035282 36.1663314,40.0127473 C36.3785767,40.2219663 36.4817536,40.5020819 36.4501972,40.7834156 L35.9716081,45.6706244 C35.9250881,46.1900867 35.4401446,46.5898928 34.8586103,46.5882227 Z M35.7273704,37.0196078 L30.2062624,37.0196078 C29.5964177,37.0196078 29.1020408,36.5436108 29.1020408,35.9564386 L30.6037822,19.445421 C30.6711655,18.9085577 31.1463683,18.5059261 31.7080038,18.5098321 L37.2291117,18.5098321 C37.8389565,18.5098321 38.3333333,18.9858292 38.3333333,19.5730013 L36.7874231,36.0946506 C36.71732,36.6114677 36.2684318,37.0031485 35.7273704,37.0196078 Z M68.1907868,17.7655375 C68.7783609,18.4477209 69.0654113,19.3359027 68.9874243,20.2304671 L66.8294442,44.7595227 C66.7602449,45.5618649 66.4022166,46.3125114 65.8210422,46.8737509 L48.1740082,63.9078173 C47.5440361,64.5136721 46.7011436,64.8515656 45.8244317,64.849701 L27.0379034,64.849701 L10.5001116,80 L11.780782,64.8396809 L3.37070981,64.8396809 C2.42614186,64.8404154 1.52467299,64.4469919 0.886144518,63.7553546 C0.247616048,63.0637173 -0.0692823639,62.1374374 0.0127313353,61.2024067 L5.14549723,3.00601995 C5.32162283,1.29571214 6.77326374,-0.00377492304 8.50347571,8.23911697e-06 L51.3303063,8.23911697e-06 C52.3155567,-0.000274507348 53.2515294,0.428127083 53.8916472,1.17235281 L68.1907868,17.7655375 Z M55.1118136,40.0801644 L56.4832402,24.9398854 C56.5364472,24.0422509 56.2238954,23.1611024 55.6160145,22.4949959 L47.548799,13.2364798 C46.9095165,12.5050105 45.982605,12.084699 45.0076261,12.0841753 L19.5958971,12.0841753 C17.8656851,12.0803922 16.4140442,13.3798792 16.2379186,15.090187 L13.2127128,49.1583198 C13.1430685,50.0904539 13.4642119,51.0097453 14.1001037,51.6985265 C14.7359954,52.3873077 15.6300918,52.7843324 16.5706913,52.795594 L41.5588914,52.795594 C42.4258216,52.7976549 43.2601656,52.4674704 43.8882999,51.8737504 L54.1034116,42.2044127 C54.6867718,41.6406314 55.0449815,40.8860452 55.1118136,40.0801644 Z"
                  />
                </svg>
              </span>
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-baseline justify-between gap-2">
                  <div class="flex items-baseline gap-1.5 text-[13px]">
                    <span class="font-bold text-[#ecebf1]">{{ entry.author }}</span>
                    <span class="font-semibold text-[#f59e0b]">donated {{ entry.amount }}</span>
                  </div>
                  <span class="text-[10.5px] text-[#9896a8]"
                    >DonationAlerts · {{ entry.time }}</span
                  >
                </div>
                <p class="mt-0.5 text-[12.5px] leading-[1.4] text-[#9896a8]">
                  {{ entry.message }}
                </p>
              </div>
            </div>
            <div
              v-else
              :class="[
                'flex items-start gap-2.5 px-3 py-2',
                entry.firstMessage ? 'bg-[#f59e0b]/11' : '',
                activeTab === ActiveTab.MyChannels
                  ? entry.platform === PlatformKind.Kick
                    ? 'border-l-2 border-l-[#53fc18]'
                    : entry.platform === PlatformKind.Youtube
                      ? 'border-l-2 border-l-[#ff0033]'
                      : entry.platform === PlatformKind.VkPlay
                        ? 'border-l-2 border-l-[#0077ff]'
                        : 'border-l-2 border-l-[#9146ff]'
                  : '',
              ]"
            >
              <ChatUserAvatar
                :name="entry.author"
                size-class="mt-0.5 h-7 w-7"
                :fallback-bg="entry.avatarBg"
                :fallback-text="entry.avatarText"
              />

              <div class="min-w-0 flex-1">
                <div
                  v-if="entry.replyTo"
                  class="mb-0.5 flex items-center gap-1 truncate text-[11px] text-[#9896a8]"
                >
                  <Reply class="h-3 w-3 shrink-0" />
                  <span class="font-medium text-[#ecebf1]/90">{{ entry.replyTo.author }}</span>
                  <span class="truncate">: {{ entry.replyTo.text }}</span>
                </div>
                <div class="flex flex-wrap items-center gap-1.5">
                  <ChatRoleBadge
                    v-if="entry.author === 'Satont'"
                    role="broadcaster"
                    :platform="entry.platform === PlatformKind.Kick ? 'kick' : 'twitch'"
                  />
                  <ChatRoleBadge
                    v-else-if="entry.author === 'alexue4'"
                    role="sub"
                    :platform="entry.platform === PlatformKind.Kick ? 'kick' : 'twitch'"
                  />
                  <ChatRoleBadge
                    v-else-if="entry.author === 'infybtw'"
                    role="mod"
                    :platform="entry.platform === PlatformKind.Kick ? 'kick' : 'twitch'"
                  />
                  <ChatRoleBadge
                    v-else-if="entry.author === 'Lanxre'"
                    role="vip"
                    :platform="entry.platform === PlatformKind.Kick ? 'kick' : 'twitch'"
                  />
                  <ChatRoleBadge
                    v-else-if="entry.author === 'TwirApp' || entry.author === 'TwirBot'"
                    role="bot"
                    :platform="entry.platform === PlatformKind.Kick ? 'kick' : 'twitch'"
                  />
                  <span class="text-[13px] font-semibold" :style="{ color: entry.authorColor }">
                    {{ entry.author }}
                  </span>
                  <span
                    v-if="entry.firstMessage"
                    class="rounded bg-[#f59e0b]/20 px-1.5 py-0.5 text-[10px] font-medium text-[#fbbf24]"
                  >
                    First message
                  </span>
                  <span class="text-[11px] text-[#9896a8]">{{ entry.time }}</span>
                </div>
                <p class="mt-0.5 text-[13px] leading-[1.45] text-[#ecebf1]">
                  <span
                    v-if="entry.replyTo"
                    class="mr-1.5 inline-flex items-center gap-1 rounded-full border border-white/12 bg-white/[0.06] py-0 pr-2 pl-0.5 align-middle text-[12px] font-medium text-[#86efac]"
                  >
                    <ChatUserAvatar :name="entry.replyTo.author" size-class="h-4 w-4" />
                    <span>@{{ entry.replyTo.author }}</span>
                  </span>
                  <template v-for="(part, idx) in entry.parts" :key="idx">
                    <span
                      v-if="part.kind === 'mention'"
                      class="inline-flex items-center gap-1 rounded-full border border-white/12 bg-white/[0.06] py-0 pr-2 pl-0.5 align-middle text-[12px] font-medium text-[#86efac]"
                    >
                      <ChatUserAvatar :name="part.text" size-class="h-4 w-4" />
                      <span>{{ part.text }}</span>
                    </span>
                    <span
                      v-else-if="part.kind === 'link'"
                      class="text-[#a78bfa] underline underline-offset-2"
                      >{{ part.text }}</span
                    >
                    <img
                      v-else-if="part.kind === 'emote' && part.emote"
                      :src="emoteSrc(part.emote)"
                      :alt="part.emote.name"
                      :title="part.emote.name"
                      class="ml-1 inline-block h-6 w-auto align-middle object-contain"
                      draggable="false"
                    />
                    <template v-else>{{ part.text }}</template>
                  </template>
                </p>
              </div>
            </div>
          </div>
        </TransitionGroup>
        <Transition name="emote-pop">
          <div
            v-if="emotePickerOpen"
            class="absolute right-2.5 bottom-2 z-20 w-[290px] overflow-hidden rounded-[10px] border border-[#2f2d39] bg-[#25242d] shadow-[0_8px_32px_#00000066]"
          >
            <!-- Search emotes header -->
            <div class="flex items-center gap-2 border-b border-[#2f2d39] px-3 py-2.5">
              <Search class="h-[13px] w-[13px] shrink-0 text-[#9896a8]" />
              <span class="h-3.5 w-[1.5px] bg-[#a78bfa]" />
              <span class="text-[13px] text-[#9896a8]">Search emotes...</span>
            </div>

            <!-- Left vertical provider sidebar + Right emote grid -->
            <div class="flex">
              <div
                class="flex w-[50px] shrink-0 flex-col items-center gap-0.5 border-r border-[#2f2d39] p-2"
              >
                <span
                  class="inline-flex h-8 w-[34px] items-center justify-center rounded-[6px] bg-[#a78bfa]/15 text-[#a78bfa]"
                  title="Global"
                >
                  <Globe class="h-4 w-4" />
                </span>
                <span
                  class="inline-flex h-8 w-[34px] items-center justify-center rounded-[6px] font-mono text-[10px] font-bold text-[#d4d2df]"
                  title="7TV"
                >
                  7v
                </span>
                <span
                  class="inline-flex h-8 w-[34px] items-center justify-center rounded-[6px] font-mono text-[9px] font-bold text-[#9896a8]"
                  title="FFZ"
                >
                  FFZ
                </span>
                <span
                  class="inline-flex h-8 w-[34px] items-center justify-center rounded-[6px] font-mono text-[9px] font-bold text-[#ef4444]/80"
                  title="BTTV"
                >
                  BT
                </span>
              </div>

              <div class="flex-1 p-2.5">
                <div class="mb-1.5 text-[10px] font-semibold tracking-wider text-[#9896a8]">
                  GLOBAL
                </div>
                <div class="grid grid-cols-4 gap-1.5">
                  <div
                    v-for="emote in EMOTES"
                    :key="emote.id"
                    :ref="(el) => setEmoteTileRef(emote.id, el)"
                    :class="[
                      'flex h-11 items-center justify-center rounded-[6px] p-1 transition',
                      hoveredEmoteId === emote.id
                        ? 'scale-105 bg-[#a78bfa]/15'
                        : 'bg-[#a78bfa]/[0.06]',
                    ]"
                  >
                    <img
                      :src="emoteSrc(emote)"
                      :alt="emote.name"
                      :title="emote.name"
                      class="h-8 w-8 object-contain"
                      draggable="false"
                    />
                  </div>
                </div>
              </div>
            </div>
          </div>
        </Transition>
      </div>
      <div
        class="flex min-h-[38px] shrink-0 items-center gap-1.5 border-t border-[#2f2d39] bg-[#17161c] px-1.5 py-1 transition-colors duration-200"
      >
        <div class="flex shrink-0 items-center gap-0.5 border-r border-[#2f2d39] pr-[5px]">
          <span
            v-if="activeTab === ActiveTab.Kick"
            class="inline-flex h-7 w-6 items-center justify-center rounded-[5px] bg-[#53fc18]/[0.16]"
          >
            <svg
              class="h-3.5 w-3.5 shrink-0 text-[#53fc18]"
              viewBox="0 0 24 24"
              fill="currentColor"
            >
              <path
                d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
              />
            </svg>
          </span>
          <template v-else>
            <button
              ref="kickTargetBtnRef"
              type="button"
              :aria-pressed="sendToKick"
              aria-label="Toggle Kick target"
              :class="[
                'inline-flex h-7 w-6 cursor-pointer items-center justify-center rounded-[5px] transition',
                sendToKick
                  ? 'bg-[#53fc18]/[0.16] text-[#53fc18]'
                  : 'bg-transparent text-[#9896a8]/40 opacity-55 hover:bg-white/5',
              ]"
              @click="togglePlatformTarget(PlatformKind.Kick)"
            >
              <svg class="h-3.5 w-3.5 shrink-0" viewBox="0 0 24 24" fill="currentColor">
                <path
                  d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
                />
              </svg>
            </button>
            <button
              ref="twitchTargetBtnRef"
              type="button"
              :aria-pressed="sendToTwitch"
              aria-label="Toggle Twitch target"
              :class="[
                'inline-flex h-7 w-6 cursor-pointer items-center justify-center rounded-[5px] transition',
                sendToTwitch
                  ? 'bg-[#9146ff]/[0.16] text-[#9146ff]'
                  : 'bg-transparent text-[#9896a8]/40 opacity-55 hover:bg-white/5',
              ]"
              @click="togglePlatformTarget(PlatformKind.Twitch)"
            >
              <svg class="h-3.5 w-3.5 shrink-0" viewBox="0 0 24 24" fill="currentColor">
                <path
                  d="M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z"
                />
              </svg>
            </button>
          </template>
        </div>

        <div
          class="flex min-w-0 flex-1 items-center gap-1.5 overflow-hidden text-[13px] whitespace-nowrap"
        >
          <template v-if="composerText || composerEmote">
            <span v-if="composerText" class="truncate text-[#ecebf1]">{{ composerText }}</span>
            <img
              v-if="composerEmote"
              :src="emoteSrc(composerEmote)"
              :alt="composerEmote.name"
              :title="composerEmote.name"
              class="h-5 w-auto shrink-0 object-contain"
              draggable="false"
            />
            <span
              class="composer-caret inline-block h-3.5 w-[1.5px] shrink-0"
              :class="activeTab === ActiveTab.Kick ? 'bg-[#53fc18]' : 'bg-[#a78bfa]'"
            />
          </template>
          <span v-else class="text-[#9896a8]/60">Send a message...</span>
        </div>

        <button
          ref="smileBtnRef"
          type="button"
          class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[5px] transition"
          :class="emotePickerOpen ? 'bg-[#a78bfa]/15 text-[#a78bfa]' : 'text-[#9896a8]'"
          aria-label="Emote picker"
        >
          <Smile class="h-4 w-4" />
        </button>
        <span
          class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[6px] transition"
          :class="composerText || composerEmote ? 'text-[#a78bfa]' : 'text-[#9896a8] opacity-45'"
          aria-hidden="true"
        >
          <Send class="h-[15px] w-[15px]" />
        </span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.demo-cursor {
  transition:
    transform 0.62s cubic-bezier(0.22, 1, 0.36, 1),
    opacity 0.22s ease;
}

.cursor-ripple {
  animation: cursor-ripple-out 0.34s ease-out forwards;
}

@keyframes cursor-ripple-out {
  from {
    opacity: 0.9;
    transform: scale(0.45);
  }
  to {
    opacity: 0;
    transform: scale(1.6);
  }
}

.emote-pop-enter-active,
.emote-pop-leave-active {
  transition:
    opacity 0.18s ease,
    transform 0.2s cubic-bezier(0.22, 1, 0.36, 1);
}

.emote-pop-enter-from,
.emote-pop-leave-to {
  opacity: 0;
  transform: translateY(6px) scale(0.97);
}

.chat-msg-enter-active {
  transition:
    opacity 0.26s ease-out,
    transform 0.28s cubic-bezier(0.22, 1, 0.36, 1);
}

.chat-msg-move {
  transition: transform 0.28s cubic-bezier(0.22, 1, 0.36, 1);
}

.chat-msg-enter-from {
  opacity: 0;
  transform: translateY(10px);
}

.composer-caret {
  animation: caret-blink 0.9s steps(2, start) infinite;
}

@keyframes caret-blink {
  to {
    visibility: hidden;
  }
}
</style>
