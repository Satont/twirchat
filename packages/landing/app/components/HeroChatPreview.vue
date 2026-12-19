<script setup lang="ts">
import {
  AlertTriangle,
  Bell,
  Clock,
  CornerDownRight,
  Globe,
  Home,
  MessageSquare,
  Monitor,
  MoreVertical,
  Pause,
  Play,
  Plus,
  Search,
  Settings,
  SlidersHorizontal,
  Smile,
  Users,
} from 'lucide-vue-next'
import { computed, nextTick, onUnmounted, ref, watch, type ComponentPublicInstance } from 'vue'

import { usePreviewVisibility } from '~/composables/usePreviewVisibility'

type PlatformKind = 'twitch' | 'kick' | 'youtube' | 'vkplay'
type ActiveTab = 'my-channels' | 'kick'

interface EmoteDef {
  id: string
  name: string
  provider: '7TV' | 'BTTV' | 'FFZ'
  glyph: string
  bg: string
  accent: string
}

interface MessagePart {
  text: string
  kind?: 'mention' | 'link' | 'emote'
  emote?: EmoteDef
}

interface ChatFeedMessage {
  uid: number
  kind: 'message'
  platform: PlatformKind
  initial: string
  avatarBg: string
  avatarText: string
  author: string
  authorColor: string
  time: string
  firstMessage?: boolean
  replyTo?: { author: string; text: string }
  parts: MessagePart[]
}

interface ChatFeedAnnouncement {
  uid: number
  kind: 'announcement'
  initial: string
  avatarBg: string
  avatarText: string
  author: string
  authorColor: string
  time: string
  text: string
}

interface ChatFeedAutoMod {
  uid: number
  kind: 'automod'
  reason: string
  time: string
  author: string
  text: string
  decision: 'pending' | 'allowed' | 'denied'
}

interface ChatFeedDonation {
  uid: number
  kind: 'donation'
  author: string
  amount: string
  time: string
  message: string
}

type ChatFeedItem = ChatFeedMessage | ChatFeedAnnouncement | ChatFeedAutoMod | ChatFeedDonation

type FeedTemplate =
  | Omit<ChatFeedMessage, 'uid' | 'time'>
  | Omit<ChatFeedAnnouncement, 'uid' | 'time'>
  | Omit<ChatFeedAutoMod, 'uid' | 'time' | 'decision'>
  | Omit<ChatFeedDonation, 'uid' | 'time'>

const EMOTES: EmoteDef[] = [
  { id: 'pagman', name: 'PagMan', provider: '7TV', glyph: '😮', bg: '#2e2547', accent: '#c4b5fd' },
  { id: 'catjam', name: 'catJAM', provider: '7TV', glyph: '🐱', bg: '#1e3529', accent: '#86efac' },
  { id: 'kekw', name: 'KEKW', provider: 'BTTV', glyph: '😆', bg: '#3b2c1a', accent: '#fcd34d' },
  { id: 'clap', name: 'Clap', provider: 'BTTV', glyph: '👏', bg: '#1f2f46', accent: '#7dd3fc' },
  { id: 'ez', name: 'EZ', provider: '7TV', glyph: '😎', bg: '#2b2440', accent: '#a78bfa' },
  { id: 'hype', name: 'POGGERS', provider: 'FFZ', glyph: '🔥', bg: '#3f222a', accent: '#fda4af' },
  { id: 'gg', name: 'FeelsGood', provider: 'BTTV', glyph: '✨', bg: '#1e3236', accent: '#5eead4' },
  { id: 'ggwp', name: 'NODDERS', provider: '7TV', glyph: '🫡', bg: '#273123', accent: '#bef264' },
]

const MY_CHANNELS_SCRIPT: FeedTemplate[] = [
  {
    kind: 'announcement',
    initial: 'J',
    avatarBg: '#d8b4fe',
    avatarText: '#3b0764',
    author: 'juniper',
    authorColor: '#c4b5fd',
    text: 'Tonight we’re building a little harbor town.',
  },
  {
    kind: 'message',
    platform: 'twitch',
    initial: 'R',
    avatarBg: '#a7f3d0',
    avatarText: '#064e3b',
    author: 'reed',
    authorColor: '#86efac',
    firstMessage: true,
    parts: [{ text: 'First time here. I love the tiny boats!' }],
  },
  {
    kind: 'message',
    platform: 'kick',
    initial: 'K',
    avatarBg: '#99f6e4',
    avatarText: '#134e4a',
    author: 'kite',
    authorColor: '#5eead4',
    parts: [
      { text: 'Welcome ' },
      { text: '@reed', kind: 'mention' },
      { text: '! The docks are next.' },
    ],
  },
  {
    kind: 'automod',
    reason: 'Held for swearing.',
    author: 'reed',
    text: 'That lighthouse looks damn good.',
  },
  {
    kind: 'donation',
    author: 'luna',
    amount: '250 RUB',
    message: 'For the lighthouse! This build is making my evening.',
  },
  {
    kind: 'message',
    platform: 'twitch',
    initial: 'M',
    avatarBg: '#f9a8d4',
    avatarText: '#500724',
    author: 'mica',
    authorColor: '#f472b6',
    replyTo: { author: 'bluejay', text: 'What if the shop signs match the boats?' },
    parts: [{ text: 'Yes! That would tie the street together.' }],
  },
  {
    kind: 'message',
    platform: 'youtube',
    initial: 'B',
    avatarBg: '#bae6fd',
    avatarText: '#0c4a6e',
    author: 'bluejay',
    authorColor: '#7dd3fc',
    parts: [
      { text: 'I put the color notes at ' },
      { text: 'https://twir.app/palette', kind: 'link' },
    ],
  },
  {
    kind: 'message',
    platform: 'vkplay',
    initial: 'A',
    avatarBg: '#bfdbfe',
    avatarText: '#1e3a8a',
    author: 'artem_live',
    authorColor: '#60a5fa',
    parts: [{ text: 'All 4 chats in one window without lag is actually insane.' }],
  },
  {
    kind: 'donation',
    author: 'sova',
    amount: '500 RUB',
    message: 'Add a rooftop cat by the harbor bell!',
  },
]

const KICK_SCRIPT: FeedTemplate[] = [
  {
    kind: 'message',
    platform: 'kick',
    initial: 'L',
    avatarBg: '#bae6fd',
    avatarText: '#0c4a6e',
    author: 'lena',
    authorColor: '#7dd3fc',
    parts: [{ text: 'Welcome in! The co-op run starts in a minute.' }],
  },
  {
    kind: 'message',
    platform: 'kick',
    initial: 'K',
    avatarBg: '#99f6e4',
    avatarText: '#134e4a',
    author: 'kite',
    authorColor: '#5eead4',
    parts: [{ text: 'Has anyone found the shortcut yet?' }],
  },
  {
    kind: 'message',
    platform: 'kick',
    initial: 'N',
    avatarBg: '#fed7aa',
    avatarText: '#7c2d12',
    author: 'nova',
    authorColor: '#fdba74',
    parts: [{ text: 'Behind the waterfall, if you have the hook.' }],
  },
  {
    kind: 'message',
    platform: 'kick',
    initial: 'A',
    avatarBg: '#fecaca',
    avatarText: '#7f1d1d',
    author: 'atlas',
    authorColor: '#fca5a5',
    replyTo: { author: 'nova', text: 'Behind the waterfall, if you have the hook.' },
    parts: [{ text: 'That explains the ledge!' }],
  },
  {
    kind: 'message',
    platform: 'kick',
    initial: 'K',
    avatarBg: '#99f6e4',
    avatarText: '#134e4a',
    author: 'kite',
    authorColor: '#5eead4',
    firstMessage: true,
    parts: [{ text: 'First co-op night here. The vibes are great.' }],
  },
  {
    kind: 'message',
    platform: 'kick',
    initial: 'N',
    avatarBg: '#fed7aa',
    avatarText: '#7c2d12',
    author: 'nova',
    authorColor: '#fdba74',
    parts: [
      { text: 'Welcome ' },
      { text: '@kite', kind: 'mention' },
      { text: '! Grab the spare lantern.' },
    ],
  },
  {
    kind: 'message',
    platform: 'kick',
    initial: 'L',
    avatarBg: '#bae6fd',
    avatarText: '#0c4a6e',
    author: 'lena',
    authorColor: '#7dd3fc',
    parts: [{ text: 'Checkpoint reached. That’s a win in my book.' }],
  },
]

const MAX_VISIBLE = 10
const BASE_SECONDS = 20 * 3600 + 42 * 60

function formatClock(totalSeconds: number): string {
  const secs = totalSeconds % 86400
  const hh = String(Math.floor(secs / 3600)).padStart(2, '0')
  const mm = String(Math.floor((secs % 3600) / 60)).padStart(2, '0')
  const ss = String(secs % 60).padStart(2, '0')
  return `${hh}:${mm}:${ss}`
}

let nextUid = 1
let clockSec = BASE_SECONDS

function materialize(template: FeedTemplate): ChatFeedItem {
  const uid = nextUid++
  const time = formatClock(clockSec)
  clockSec += 4

  if (template.kind === 'automod') {
    return { ...template, uid, time, decision: 'pending' }
  }
  return { ...template, uid, time }
}

const windowRef = ref<HTMLElement | null>(null)
const tabMyChannelsRef = ref<HTMLElement | null>(null)
const tabKickRef = ref<HTMLElement | null>(null)
const smileBtnRef = ref<HTMLElement | null>(null)
const emoteTileRefs = ref<Record<string, HTMLElement | null>>({})

function setEmoteTileRef(id: string, el: Element | ComponentPublicInstance | null): void {
  if (el instanceof HTMLElement) {
    emoteTileRefs.value[id] = el
  } else {
    emoteTileRefs.value[id] = null
  }
}

const activeTab = ref<ActiveTab>('my-channels')
const myChannelsItems = ref<ChatFeedItem[]>(
  MY_CHANNELS_SCRIPT.slice(0, 6).map((t) => materialize(t)),
)
const kickItems = ref<ChatFeedItem[]>(KICK_SCRIPT.slice(0, 6).map((t) => materialize(t)))
const paused = ref(false)
const rateText = ref('0.6 msg/s')
const composerText = ref('')
const composerEmote = ref<EmoteDef | null>(null)
const isTyping = ref(false)
const sendPulse = ref(false)
const emotePickerOpen = ref(false)
const hoveredEmoteId = ref<string | null>(null)

// Animated cursor state
const cursorVisible = ref(false)
const cursorX = ref(240)
const cursorY = ref(240)
const cursorClicking = ref(false)
const rippleActive = ref(false)

const visibleItems = computed(() =>
  activeTab.value === 'my-channels' ? myChannelsItems.value : kickItems.value,
)

let myChannelsCursor = 6
let kickCursor = 6
let feedTimerId: ReturnType<typeof setInterval> | null = null
let runGeneration = 0
let disposed = false

const rateSamples = ['0.6 msg/s', '0.8 msg/s', '1.1 msg/s', '0.9 msg/s', '0.7 msg/s']
let rateIndex = 0

function appendToTab(tab: ActiveTab, item: ChatFeedItem): void {
  const target = tab === 'my-channels' ? myChannelsItems : kickItems
  const updated = [...target.value, item]
  target.value =
    updated.length > MAX_VISIBLE ? updated.slice(updated.length - MAX_VISIBLE) : updated
  rateIndex = (rateIndex + 1) % rateSamples.length
  rateText.value = rateSamples[rateIndex] ?? '0.6 msg/s'
}

function waitMs(ms: number, gen: number): Promise<boolean> {
  return new Promise((resolve) => {
    const start = Date.now()
    const check = (): void => {
      if (disposed || gen !== runGeneration) {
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
  for (let i = 1; i <= text.length; i += 1) {
    if (disposed || gen !== runGeneration) return false
    composerText.value = text.slice(0, i)
    const ch = text[i - 1]
    const delay = ch === ' ' ? 68 : ch === '.' || ch === '!' ? 110 : 44
    if (!(await waitMs(delay, gen))) return false
  }
  return true
}

async function sendComposer(tab: ActiveTab, gen: number): Promise<boolean> {
  const parts: MessagePart[] = []
  if (composerText.value) {
    parts.push({ text: composerEmote.value ? `${composerText.value} ` : composerText.value })
  }
  if (composerEmote.value) {
    parts.push({ text: composerEmote.value.name, kind: 'emote', emote: composerEmote.value })
  }
  if (parts.length === 0) return true

  const sent = materialize({
    kind: 'message',
    platform: tab === 'kick' ? 'kick' : 'twitch',
    initial: 'P',
    avatarBg: tab === 'kick' ? '#bbf7d0' : '#c4b5fd',
    avatarText: tab === 'kick' ? '#052e16' : '#2e1065',
    author: 'pixelharbor',
    authorColor: tab === 'kick' ? '#53fc18' : '#a78bfa',
    parts,
  })

  appendToTab(tab, sent)
  composerText.value = ''
  composerEmote.value = null
  isTyping.value = false
  sendPulse.value = true
  if (!(await waitMs(280, gen))) return false
  sendPulse.value = false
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
  const targetEl = targetTab === 'kick' ? tabKickRef.value : tabMyChannelsRef.value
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
  }> = [
    {
      tab: 'my-channels',
      text: 'Building the lighthouse next!',
      emoteId: 'pagman',
    },
    {
      tab: 'kick',
      text: 'Jumping into Kick — co-op run starts now!',
      emoteId: null,
    },
    {
      tab: 'kick',
      text: 'Checkpoint cleared, lets gooo',
      emoteId: 'catjam',
    },
    {
      tab: 'my-channels',
      text: 'Thanks for the tip @luna — adding the bell!',
      emoteId: 'clap',
    },
  ]

  let index = 0
  if (!(await waitMs(1200, gen))) return

  while (!disposed && gen === runGeneration) {
    const step = cycles[index % cycles.length]
    index += 1
    if (!step) break

    if (activeTab.value !== step.tab) {
      if (!(await switchTabWithCursor(step.tab, gen))) return
      if (!(await waitMs(600, gen))) return
    }

    if (!(await typeLine(step.text, gen))) return
    if (step.emoteId) {
      if (!(await pickEmoteWithCursor(step.emoteId, gen))) return
    } else {
      if (!(await waitMs(320, gen))) return
    }

    if (!(await sendComposer(step.tab, gen))) return
    if (!(await waitMs(2200, gen))) return
  }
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
    tab === 'my-channels'
      ? MY_CHANNELS_SCRIPT[myChannelsCursor++ % MY_CHANNELS_SCRIPT.length]
      : KICK_SCRIPT[kickCursor++ % KICK_SCRIPT.length]

  if (tpl) {
    appendToTab(tab, materialize(tpl))
  }
}

function decideAutoMod(uid: number, decision: 'allowed' | 'denied'): void {
  myChannelsItems.value = myChannelsItems.value.map((entry) => {
    if (entry.uid === uid && entry.kind === 'automod') {
      return { ...entry, decision }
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
  runDemoLoop(runGeneration).catch(() => {
    // Demo loop cancelled when hidden or unmounted
  })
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
    <!-- Ambient Twir glow behind window -->
    <div
      class="pointer-events-none absolute -inset-4 -z-10 rounded-[24px] bg-gradient-to-b from-brand/25 via-brand-blue/10 to-transparent blur-2xl"
    />

    <!-- Real TwirChat darkTheme window: bg #17161c, border #2f2d39 -->
    <div
      ref="windowRef"
      class="relative overflow-hidden rounded-xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_28px_80px_-20px_rgba(0,0,0,0.95)] [overflow-anchor:none]"
    >
      <!-- Animated Demo Pointer Cursor -->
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
          :class="activeTab === 'kick' ? 'border-[#53fc18]' : 'border-[#a78bfa]'"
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

      <!-- 1. Real AppNavigation + ChannelTabBar (navBg: #121116) -->
      <div
        class="flex h-10 items-center justify-between border-b border-[#2f2d39] bg-[#121116] px-2"
      >
        <div class="flex min-w-0 items-center gap-0.5">
          <div class="flex items-center gap-0.5 pr-1">
            <span
              class="inline-flex h-7 w-7 items-center justify-center rounded-md bg-[#a78bfa]/15 text-white"
            >
              <MessageSquare class="h-3.5 w-3.5 text-[#a78bfa]" />
            </span>
            <span
              class="relative inline-flex h-7 w-7 items-center justify-center rounded-md text-white/45"
            >
              <Globe class="h-3.5 w-3.5" />
              <span
                class="absolute top-1 right-0.5 inline-flex h-3 min-w-3 items-center justify-center rounded-full bg-[#22c55e] px-0.5 text-[8px] font-bold text-[#052e16]"
              >
                4
              </span>
            </span>
            <span
              class="hidden h-7 w-7 items-center justify-center rounded-md text-white/45 sm:inline-flex"
            >
              <Settings class="h-3.5 w-3.5" />
            </span>
            <span
              class="hidden h-7 w-7 items-center justify-center rounded-md text-white/45 sm:inline-flex"
            >
              <Monitor class="h-3.5 w-3.5" />
            </span>
          </div>

          <!-- Tab 1: My channels -->
          <button
            ref="tabMyChannelsRef"
            type="button"
            :class="[
              'flex h-10 cursor-pointer items-center gap-1.5 border-b-2 px-2.5 text-xs font-medium transition-colors',
              activeTab === 'my-channels'
                ? 'border-[#a78bfa] bg-[#1c1b22] text-[#ecebf1]'
                : 'border-transparent text-[#9896a8] hover:bg-white/[0.04] hover:text-[#ecebf1]',
            ]"
            @click="selectTabManual('my-channels')"
          >
            <Home class="h-3.5 w-3.5 shrink-0 opacity-80" />
            <span class="truncate">My channels</span>
            <span class="text-[11px] text-[#9896a8]">128</span>
          </button>

          <!-- Tab 2: NightShift (Kick) -->
          <button
            ref="tabKickRef"
            type="button"
            :class="[
              'flex h-10 cursor-pointer items-center gap-1.5 border-b-2 px-2.5 text-xs font-medium transition-colors',
              activeTab === 'kick'
                ? 'border-[#53fc18] bg-[#1c1b22] text-[#ecebf1]'
                : 'border-transparent text-[#9896a8] hover:bg-white/[0.04] hover:text-[#ecebf1]',
            ]"
            @click="selectTabManual('kick')"
          >
            <svg class="h-3 w-3 shrink-0 text-[#53fc18]" viewBox="0 0 24 24" fill="currentColor">
              <path
                d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
              />
            </svg>
            <span class="truncate">NightShift</span>
            <span class="text-[11px] text-[#9896a8]">386</span>
          </button>

          <span class="inline-flex h-7 w-6 items-center justify-center text-white/45">
            <Plus class="h-3.5 w-3.5" />
          </span>
        </div>

        <div class="hidden items-center gap-1 pr-1 text-[11px] text-white/45 sm:flex">
          <Search class="h-3 w-3" />
        </div>
      </div>

      <!-- 2. Real Pane Header + Feed Controls -->
      <div
        class="flex h-10 shrink-0 items-center justify-between gap-2 border-b border-[#2f2d39] bg-[#17161c] px-3"
      >
        <div v-if="activeTab === 'my-channels'" class="flex min-w-0 items-center gap-2">
          <span class="text-[10px] font-semibold tracking-wider text-[#9896a8]">LIVE CHAT</span>
          <span
            class="inline-flex items-center gap-1.5 rounded-full border border-[#a78bfa]/40 bg-[#a78bfa]/12 px-2 py-0.5 text-[11px] font-medium text-[#ecebf1]"
          >
            <span class="h-1.5 w-1.5 rounded-full bg-[#a78bfa]" />
            <span>pixelharbor</span>
            <span class="text-[#9896a8]">128</span>
          </span>
        </div>

        <div v-else class="flex min-w-0 items-center gap-1.5 text-xs">
          <span class="h-1.5 w-1.5 shrink-0 rounded-full bg-[#22c55e]" />
          <svg class="h-3 w-3 shrink-0 text-[#53fc18]" viewBox="0 0 24 24" fill="currentColor">
            <path
              d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
            />
          </svg>
          <span class="font-semibold tracking-wide text-[#ecebf1]">NIGHTSHIFT</span>
          <span class="font-medium text-[#22c55e]">386</span>
          <span class="hidden truncate text-[11px] text-[#9896a8] sm:inline">Gaming</span>
        </div>

        <div class="flex shrink-0 items-center gap-2 text-[#9896a8]">
          <span class="font-mono text-[10px]">{{ paused ? 'paused' : rateText }}</span>
          <Clock class="h-3 w-3" />
          <SlidersHorizontal class="h-3 w-3" />
          <Search class="h-3 w-3" />
          <Bell class="h-3 w-3" />
          <button
            type="button"
            class="inline-flex cursor-pointer items-center justify-center transition hover:text-white"
            :aria-label="paused ? 'Resume live chat' : 'Pause live chat'"
            @click="paused = !paused"
          >
            <Play v-if="paused" class="h-3 w-3 text-[#a78bfa]" />
            <Pause v-else class="h-3 w-3" />
          </button>
          <Users class="hidden h-3 w-3 sm:inline" />
          <MoreVertical class="h-3 w-3" />
        </div>
      </div>

      <!-- 3. Fixed-Height Live Running Chat Stream -->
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
            class="shrink-0 border-t border-white/[0.045] first:border-t-0"
          >
            <!-- Announcement -->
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
                <span
                  class="mt-0.5 inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-xs font-semibold"
                  :style="{ backgroundColor: entry.avatarBg, color: entry.avatarText }"
                >
                  {{ entry.initial }}
                </span>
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

            <!-- AutoMod Hold -->
            <div v-else-if="entry.kind === 'automod'" class="bg-[#f59e0b]/[0.07] px-3 py-2">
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

            <!-- DonationAlerts -->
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

            <!-- Standard Chat Message -->
            <div
              v-else
              :class="[
                'flex items-start gap-2 px-3 py-2',
                entry.firstMessage ? 'bg-[#f59e0b]/[0.11]' : '',
              ]"
            >
              <span class="mt-2 inline-flex h-3.5 w-6 shrink-0 items-center justify-center">
                <svg
                  v-if="entry.platform === 'twitch'"
                  class="h-3 w-3 text-[#9146ff]"
                  viewBox="0 0 24 24"
                  fill="currentColor"
                >
                  <path
                    d="M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z"
                  />
                </svg>
                <svg
                  v-else-if="entry.platform === 'kick'"
                  class="h-3 w-3 text-[#53fc18]"
                  viewBox="0 0 24 24"
                  fill="currentColor"
                >
                  <path
                    d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
                  />
                </svg>
                <svg
                  v-else-if="entry.platform === 'vkplay'"
                  class="h-3 w-3 text-[#0077ff]"
                  viewBox="0 0 24 24"
                  fill="currentColor"
                >
                  <path
                    d="M12 0C5.4 0 0 5.4 0 12s5.4 12 12 12 12-5.4 12-12S18.6 0 12 0Zm5.4 15.8h-2.1c-.8 0-1.1-.6-2.5-2-.7-.7-1-.8-1.2-.8-.2 0-.3.1-.3.5v1.8c0 .4-.1.6-1.1.6-1.7 0-3.6-1-4.9-3-2-2.8-2.5-4.9-2.5-5.3 0-.2.1-.4.5-.4h2.1c.4 0 .5.2.6.6.7 2 1.9 3.8 2.4 3.8.2 0 .3-.1.3-.6V8.6c-.1-1-.6-1.1-.6-1.5 0-.2.2-.4.4-.4h3.3c.3 0 .4.2.4.5v3.2c0 .3.1.4.2.4.2 0 .4-.1.7-.4 1.1-1.2 1.9-3.1 1.9-3.1.1-.2.3-.4.6-.4h2.1c.6 0 .8.3.6.8-.3 1.2-2.7 4.6-2.7 4.6-.2.3-.3.5 0 .9.2.3.9.9 1.4 1.4.9.8 1.5 1.5 1.7 2 .2.5-.1.7-.7.7Z"
                  />
                </svg>
                <svg v-else class="h-3 w-3 text-[#ff0033]" viewBox="0 0 24 24" fill="currentColor">
                  <path
                    d="M23.5 6.2a3 3 0 0 0-2.1-2.1C19.5 3.5 12 3.5 12 3.5s-7.5 0-9.4.6A3 3 0 0 0 .5 6.2 31.4 31.4 0 0 0 0 12a31.4 31.4 0 0 0 .5 5.8 3 3 0 0 0 2.1 2.1c1.9.6 9.4.6 9.4.6s7.5 0 9.4-.6a3 3 0 0 0 2.1-2.1A31.4 31.4 0 0 0 24 12a31.4 31.4 0 0 0-.5-5.8ZM9.6 15.6V8.4l6.3 3.6-6.3 3.6Z"
                  />
                </svg>
              </span>

              <span
                class="mt-0.5 inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-xs font-semibold"
                :style="{ backgroundColor: entry.avatarBg, color: entry.avatarText }"
              >
                {{ entry.initial }}
              </span>

              <div class="min-w-0 flex-1">
                <div
                  v-if="entry.replyTo"
                  class="mb-0.5 flex items-center gap-1 truncate text-[11px] text-[#9896a8]"
                >
                  <CornerDownRight class="h-3 w-3 shrink-0" />
                  <span class="font-medium text-[#ecebf1]/80">{{ entry.replyTo.author }}</span>
                  <span class="truncate">: {{ entry.replyTo.text }}</span>
                </div>
                <div class="flex flex-wrap items-center gap-1.5">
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
                <p class="mt-0.5 text-[13px] leading-[1.4] text-[#ecebf1]">
                  <template v-for="(part, idx) in entry.parts" :key="idx">
                    <span v-if="part.kind === 'mention'" class="font-medium text-[#86efac]">{{
                      part.text
                    }}</span>
                    <span v-else-if="part.kind === 'link'" class="text-[#a78bfa]">{{
                      part.text
                    }}</span>
                    <span
                      v-else-if="part.kind === 'emote' && part.emote"
                      class="inline-flex items-center gap-1 rounded-md border border-white/[0.1] px-1.5 py-0.5 align-middle text-[11px] font-semibold"
                      :style="{ backgroundColor: part.emote.bg, color: part.emote.accent }"
                    >
                      <span>{{ part.emote.glyph }}</span>
                      <span>{{ part.emote.name }}</span>
                    </span>
                    <template v-else>{{ part.text }}</template>
                  </template>
                </p>
              </div>
            </div>
          </div>
        </TransitionGroup>

        <!-- Real EmotePicker Popover (anchored above composer) -->
        <Transition name="emote-pop">
          <div
            v-if="emotePickerOpen"
            class="absolute right-2.5 bottom-2 z-20 w-[264px] overflow-hidden rounded-xl border border-[#34323f] bg-[#1f1e26] shadow-[0_18px_48px_-12px_rgba(0,0,0,0.9)]"
          >
            <div
              class="flex items-center justify-between border-b border-white/[0.07] bg-[#17161c] px-3 py-2 text-[11px]"
            >
              <div class="flex items-center gap-2 font-semibold">
                <span class="text-[#a78bfa]">7TV</span>
                <span class="text-[#9896a8]">BTTV</span>
                <span class="text-[#9896a8]">FFZ</span>
              </div>
              <span class="font-mono text-[10px] text-[#9896a8]">Channel emotes</span>
            </div>

            <div class="grid grid-cols-4 gap-1.5 p-2.5">
              <div
                v-for="emote in EMOTES"
                :key="emote.id"
                :ref="(el) => setEmoteTileRef(emote.id, el)"
                :class="[
                  'flex flex-col items-center justify-center rounded-lg border px-1 py-2 transition',
                  hoveredEmoteId === emote.id
                    ? 'scale-105 border-[#a78bfa] bg-[#a78bfa]/20'
                    : 'border-white/[0.06] bg-[#17161c]',
                ]"
              >
                <span class="text-base leading-none">{{ emote.glyph }}</span>
                <span class="mt-1 max-w-full truncate text-[9px] font-medium text-[#ecebf1]/80">
                  {{ emote.name }}
                </span>
              </div>
            </div>
          </div>
        </Transition>
      </div>

      <!-- 4. Real Bottom Composer (switches platform icon between Twitch & Kick!) -->
      <div class="border-t border-[#2f2d39] bg-[#1c1b22] p-2">
        <div
          :class="[
            'flex h-9 items-center gap-2 rounded-md border bg-[#17161c] px-2 transition-colors duration-200',
            isTyping
              ? activeTab === 'kick'
                ? 'border-[#53fc18]/60 shadow-[0_0_0_1px_rgba(83,252,24,0.18)]'
                : 'border-[#a78bfa]/65 shadow-[0_0_0_1px_rgba(167,139,250,0.2)]'
              : sendPulse
                ? 'border-[#22c55e]/60'
                : 'border-[#2f2d39]',
          ]"
        >
          <span
            v-if="activeTab === 'kick'"
            class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded border border-[#53fc18]/40 bg-[#53fc18]/12 text-[#53fc18]"
          >
            <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="currentColor">
              <path
                d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
              />
            </svg>
          </span>
          <span
            v-else
            class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded border border-[#a78bfa]/35 bg-[#a78bfa]/12 text-[#a78bfa]"
          >
            <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="currentColor">
              <path
                d="M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z"
              />
            </svg>
          </span>

          <div
            class="flex min-w-0 flex-1 items-center gap-1.5 overflow-hidden text-xs whitespace-nowrap"
          >
            <template v-if="composerText || composerEmote">
              <span v-if="composerText" class="truncate text-[#ecebf1]">{{ composerText }}</span>
              <span
                v-if="composerEmote"
                class="inline-flex shrink-0 items-center gap-1 rounded border border-white/10 px-1.5 py-0.5 text-[10px] font-semibold"
                :style="{ backgroundColor: composerEmote.bg, color: composerEmote.accent }"
              >
                <span>{{ composerEmote.glyph }}</span>
                <span>{{ composerEmote.name }}</span>
              </span>
              <span
                class="composer-caret inline-block h-3.5 w-[1.5px] shrink-0"
                :class="activeTab === 'kick' ? 'bg-[#53fc18]' : 'bg-[#a78bfa]'"
              />
            </template>
            <span v-else class="text-[#9896a8]">
              {{ activeTab === 'kick' ? 'Send to NightShift (Kick)...' : 'Send a message...' }}
            </span>
          </div>

          <button
            ref="smileBtnRef"
            type="button"
            class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded transition"
            :class="emotePickerOpen ? 'bg-[#a78bfa]/20 text-[#a78bfa]' : 'text-[#9896a8]'"
            aria-label="Emote picker"
          >
            <Smile class="h-4 w-4" />
          </button>
        </div>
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
