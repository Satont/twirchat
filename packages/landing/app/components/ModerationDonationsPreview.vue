<script setup lang="ts">
import {
  AlertTriangle,
  Bell,
  CheckCircle2,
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
  XCircle,
} from 'lucide-vue-next'
import { onUnmounted, ref, watch } from 'vue'

import { usePreviewVisibility } from '~/composables/usePreviewVisibility'

type RowKind = 'chat' | 'automod' | 'donation'
type AutoModState = 'held' | 'allowed' | 'denied'
type DonationProvider = 'DonationAlerts' | 'DonatePay'

interface ModFeedRow {
  uid: number
  kind: RowKind
  time: string
  // chat
  initial?: string
  avatarBg?: string
  avatarText?: string
  author: string
  authorColor?: string
  text: string
  // automod
  reason?: string
  autoModState?: AutoModState
  // donation
  amount?: string
  provider?: DonationProvider
}

const INITIAL_ROWS: Array<Omit<ModFeedRow, 'uid'>> = [
  {
    kind: 'chat',
    time: '20:41:44',
    initial: 'K',
    avatarBg: '#a5f3fc',
    avatarText: '#164e63',
    author: 'kite',
    authorColor: '#67e8f9',
    text: 'Evening everyone! Ready for the lighthouse stream.',
  },
  {
    kind: 'chat',
    time: '20:41:52',
    initial: 'R',
    avatarBg: '#fde68a',
    avatarText: '#78350f',
    author: 'reed',
    authorColor: '#fcd34d',
    text: 'The new shaders look super crisp tonight.',
  },
  {
    kind: 'chat',
    time: '20:42:00',
    initial: 'J',
    avatarBg: '#d8b4fe',
    avatarText: '#3b0764',
    author: 'juniper',
    authorColor: '#c4b5fd',
    text: 'We’re finishing the lighthouse tonight. What should go by the door?',
  },
  {
    kind: 'chat',
    time: '20:42:08',
    initial: 'M',
    avatarBg: '#f9a8d4',
    avatarText: '#831843',
    author: 'mica',
    authorColor: '#f9a8d4',
    text: 'A big brass bell, please.',
  },
  {
    kind: 'automod',
    time: '20:42:16',
    author: 'reed',
    text: 'That lighthouse looks damn good.',
    reason: 'swearing',
    autoModState: 'held',
  },
  {
    kind: 'chat',
    time: '20:42:24',
    initial: 'M',
    avatarBg: '#86efac',
    avatarText: '#14532d',
    author: 'moss',
    authorColor: '#86efac',
    text: 'A couple of planters would fit on either side.',
  },
  {
    kind: 'donation',
    time: '20:42:32',
    author: 'luna',
    amount: '250 RUB',
    provider: 'DonationAlerts',
    text: 'For the lighthouse! This build is making my evening.',
  },
  {
    kind: 'chat',
    time: '20:42:40',
    initial: 'B',
    avatarBg: '#93c5fd',
    avatarText: '#1e3a8a',
    author: 'bluejay',
    authorColor: '#7dd3fc',
    text: 'The lantern reflection looks so good from down at the dock.',
  },
]

const STREAM_SCRIPT: Array<Omit<ModFeedRow, 'uid' | 'time'>> = [
  {
    kind: 'chat',
    initial: 'J',
    avatarBg: '#d8b4fe',
    avatarText: '#3b0764',
    author: 'juniper',
    authorColor: '#c4b5fd',
    text: 'Thanks, luna! Let’s try the bell and a few planters.',
  },
  {
    kind: 'automod',
    author: 'vex',
    text: 'Check out my free follower boost link dot xyz',
    reason: 'spam / link',
    autoModState: 'held',
  },
  {
    kind: 'chat',
    initial: 'M',
    avatarBg: '#f9a8d4',
    avatarText: '#831843',
    author: 'mica',
    authorColor: '#f9a8d4',
    text: 'The harbor is coming together!',
  },
  {
    kind: 'donation',
    author: 'sova',
    amount: '500 RUB',
    provider: 'DonatePay',
    text: 'Add a rooftop weather vane for the lighthouse!',
  },
  {
    kind: 'chat',
    initial: 'N',
    avatarBg: '#fed7aa',
    avatarText: '#7c2d12',
    author: 'nova',
    authorColor: '#fdba74',
    text: 'Love how donations show up right next to chat.',
  },
  {
    kind: 'automod',
    author: 'reed',
    text: 'Holy crap that brass bell animation is sick!',
    reason: 'swearing',
    autoModState: 'held',
  },
  {
    kind: 'chat',
    initial: 'B',
    avatarBg: '#93c5fd',
    avatarText: '#1e3a8a',
    author: 'bluejay',
    authorColor: '#7dd3fc',
    text: 'Inline AutoMod saves so much alt-tabbing.',
  },
  {
    kind: 'donation',
    author: 'artem',
    amount: '300 RUB',
    provider: 'DonationAlerts',
    text: 'Keep the cozy night builds going!',
  },
]

const MAX_ROWS = 10

let nextUid = 1
let clockSec = 20 * 3600 + 42 * 60 + 44
let scriptIndex = 0

function nextTime(): string {
  clockSec += 4
  const hh = String(Math.floor(clockSec / 3600) % 24).padStart(2, '0')
  const mm = String(Math.floor((clockSec % 3600) / 60)).padStart(2, '0')
  const ss = String(clockSec % 60).padStart(2, '0')
  return `${hh}:${mm}:${ss}`
}

const rows = ref<ModFeedRow[]>(
  INITIAL_ROWS.map((row) => ({
    ...row,
    uid: nextUid++,
  })),
)

const msgRate = ref('0.6 msg/s')
const activeHighlightUid = ref<number | null>(null)
const activeHighlightAction = ref<'allow' | 'deny' | null>(null)

// Animated pointer cursor state
const windowRef = ref<HTMLElement | null>(null)
const actionBtnRefs = new Map<string, HTMLElement>()
const cursorX = ref(260)
const cursorY = ref(240)
const cursorVisible = ref(false)
const cursorClicking = ref(false)
const rippleActive = ref(false)
const rippleColor = ref<'allow' | 'deny'>('allow')

function setActionBtnRef(uid: number, action: 'allow' | 'deny', el: unknown): void {
  const key = `${uid}:${action}`
  if (el instanceof HTMLElement) {
    actionBtnRefs.set(key, el)
  } else {
    actionBtnRefs.delete(key)
  }
}

function resolveAutoMod(uid: number, decision: 'allowed' | 'denied'): void {
  rows.value = rows.value.map((row) =>
    row.uid === uid && row.kind === 'automod' ? { ...row, autoModState: decision } : row,
  )
  if (activeHighlightUid.value === uid) {
    activeHighlightUid.value = null
    activeHighlightAction.value = null
  }
}

let feedTimer: ReturnType<typeof setInterval> | null = null
const pendingTimers = new Set<ReturnType<typeof setTimeout>>()

function scheduleLater(fn: () => void, ms: number): void {
  const id = setTimeout(() => {
    pendingTimers.delete(id)
    fn()
  }, ms)
  pendingTimers.add(id)
}

function clearPendingTimers(): void {
  for (const id of pendingTimers) {
    clearTimeout(id)
  }
  pendingTimers.clear()
}

function moveCursorToButton(uid: number, action: 'allow' | 'deny'): boolean {
  const win = windowRef.value
  const btn = actionBtnRefs.get(`${uid}:${action}`)
  if (!win || !btn) return false
  const winRect = win.getBoundingClientRect()
  const btnRect = btn.getBoundingClientRect()
  cursorX.value = Math.round(btnRect.left - winRect.left + btnRect.width * 0.45)
  cursorY.value = Math.round(btnRect.top - winRect.top + btnRect.height * 0.55)
  return true
}

function scheduleAutoModDemo(uid: number, shouldAllow: boolean): void {
  clearPendingTimers()
  const action: 'allow' | 'deny' = shouldAllow ? 'allow' : 'deny'

  scheduleLater(() => {
    const target = rows.value.find((r) => r.uid === uid)
    if (!target || target.autoModState !== 'held') return

    const win = windowRef.value
    if (win) {
      const rect = win.getBoundingClientRect()
      cursorX.value = Math.round(rect.width * 0.55)
      cursorY.value = Math.round(rect.height * 0.72)
    }
    cursorVisible.value = true
    rippleColor.value = action

    // Fly cursor smoothly to the Allow / Deny button
    scheduleLater(() => {
      moveCursorToButton(uid, action)

      // Highlight button as cursor arrives
      scheduleLater(() => {
        const current = rows.value.find((r) => r.uid === uid)
        if (!current || current.autoModState !== 'held') {
          cursorVisible.value = false
          return
        }
        // Re-sync in case a new message shifted the row slightly
        moveCursorToButton(uid, action)
        activeHighlightUid.value = uid
        activeHighlightAction.value = action

        // Click + ripple + resolve
        scheduleLater(() => {
          cursorClicking.value = true
          rippleActive.value = true
          const stillHeld = rows.value.find((r) => r.uid === uid)
          if (stillHeld && stillHeld.autoModState === 'held') {
            resolveAutoMod(uid, shouldAllow ? 'allowed' : 'denied')
          }

          scheduleLater(() => {
            cursorClicking.value = false
          }, 140)

          scheduleLater(() => {
            rippleActive.value = false
            cursorVisible.value = false
          }, 420)
        }, 240)
      }, 640)
    }, 60)
  }, 900)
}

function pushNextRow(): void {
  const item = STREAM_SCRIPT[scriptIndex % STREAM_SCRIPT.length]
  scriptIndex += 1
  if (!item) return

  const newRow: ModFeedRow = {
    ...item,
    uid: nextUid++,
    time: nextTime(),
  }

  const next = [...rows.value, newRow]
  rows.value = next.length > MAX_ROWS ? next.slice(next.length - MAX_ROWS) : next

  const rates = ['0.6 msg/s', '0.8 msg/s', '1.1 msg/s', '0.9 msg/s']
  msgRate.value = rates[scriptIndex % rates.length] ?? '0.6 msg/s'

  if (newRow.kind === 'automod') {
    const shouldAllow = newRow.reason !== 'spam / link'
    scheduleAutoModDemo(newRow.uid, shouldAllow)
  }
}

const isVisible = usePreviewVisibility(windowRef)

function stopAnimations(): void {
  if (feedTimer !== null) {
    clearInterval(feedTimer)
    feedTimer = null
  }
  clearPendingTimers()
  cursorVisible.value = false
  cursorClicking.value = false
  rippleActive.value = false
  activeHighlightUid.value = null
  activeHighlightAction.value = null
}

function startAnimations(): void {
  if (feedTimer !== null) return
  const heldRow = rows.value.find((r) => r.kind === 'automod' && r.autoModState === 'held')
  if (heldRow) {
    scheduleAutoModDemo(heldRow.uid, heldRow.reason !== 'spam / link')
  }
  feedTimer = setInterval(pushNextRow, 2800)
}

watch(isVisible, (active) => {
  if (active) {
    startAnimations()
  } else {
    stopAnimations()
  }
})

onUnmounted(() => {
  stopAnimations()
})
</script>

<template>
  <div
    ref="windowRef"
    class="relative flex h-full flex-col overflow-hidden rounded-2xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_24px_70px_-28px_rgba(0,0,0,0.9)] select-none [overflow-anchor:none]"
  >
    <!-- Animated Demo Pointer Cursor -->
    <div
      class="mod-cursor pointer-events-none absolute top-0 left-0 z-30"
      :style="{
        transform: `translate3d(${cursorX}px, ${cursorY}px, 0)`,
        opacity: cursorVisible ? 1 : 0,
      }"
      aria-hidden="true"
    >
      <span
        v-if="rippleActive"
        class="mod-cursor-ripple absolute -top-2.5 -left-2.5 h-6 w-6 rounded-full border-2"
        :class="rippleColor === 'deny' ? 'border-[#f87171]' : 'border-[#a78bfa]'"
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
        <span
          class="relative inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]"
        >
          <Globe class="h-3.5 w-3.5" />
          <span
            class="absolute -top-0.5 -right-0.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-[#34d399] px-1 text-[8px] font-bold text-[#052e16]"
          >
            1
          </span>
        </span>
        <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
          <Settings class="h-3.5 w-3.5" />
        </span>
        <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
          <Monitor class="h-3.5 w-3.5" />
        </span>

        <!-- Active Tab: My channels -->
        <div
          class="ml-1 flex h-10 items-center gap-1.5 border-b-2 border-[#a78bfa] bg-[#25232e] px-2.5 text-[11px] font-medium text-white"
        >
          <Home class="h-3.5 w-3.5 text-[#a78bfa]" />
          <span>My channels</span>
          <span class="font-mono text-[10px] text-[#9896a8]">128</span>
        </div>

        <span class="inline-flex h-6 w-6 items-center justify-center rounded text-[#9896a8]">
          <Plus class="h-3.5 w-3.5" />
        </span>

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
          class="inline-flex items-center gap-1.5 rounded-full border border-[#a78bfa]/45 bg-[#a78bfa]/15 px-2.5 py-0.5 text-[11px] font-medium text-[#e9e4ff]"
        >
          <span class="h-1.5 w-1.5 rounded-full bg-[#a78bfa]" />
          <span>pixelharbor</span>
          <span class="font-mono text-[10px] text-[#b4b0c7]">128</span>
        </span>
      </div>

      <div class="flex items-center gap-2 text-[#8d8a9c]">
        <span class="font-mono text-[10px] text-[#9896a8]">{{ msgRate }}</span>
        <Clock class="hidden h-3 w-3 sm:block" />
        <Globe class="hidden h-3 w-3 sm:block" />
        <SlidersHorizontal class="hidden h-3 w-3 sm:block" />
        <Search class="h-3 w-3" />
        <Bell class="h-3 w-3" />
        <Pause class="h-3 w-3" />
        <Users class="hidden h-3 w-3 sm:block" />
        <MoreVertical class="h-3 w-3" />
      </div>
    </div>

    <!-- Live Chat Feed (fixed height, bottom-anchored so no layout jump) -->
    <div class="relative min-h-[380px] flex-1 overflow-hidden bg-[#17161c]">
      <TransitionGroup name="mod-msg" tag="div" class="absolute inset-x-0 bottom-0 flex flex-col">
        <div
          v-for="row in rows"
          :key="row.uid"
          class="border-t border-white/[0.045] first:border-t-0"
        >
          <!-- AutoMod Held / Resolved Row -->
          <div
            v-if="row.kind === 'automod'"
            :class="[
              'border-l-2 px-3 py-2 transition-colors duration-300',
              row.autoModState === 'held'
                ? 'border-[#f59e0b] bg-[#241e16]'
                : row.autoModState === 'allowed'
                  ? 'border-[#34d399] bg-[#15221c]'
                  : 'border-[#f87171] bg-[#24171a]',
            ]"
          >
            <div class="flex items-center justify-between gap-2 text-[11px]">
              <div class="flex min-w-0 items-center gap-1.5">
                <AlertTriangle
                  v-if="row.autoModState === 'held'"
                  class="h-3.5 w-3.5 shrink-0 text-[#fbbf24]"
                />
                <CheckCircle2
                  v-else-if="row.autoModState === 'allowed'"
                  class="h-3.5 w-3.5 shrink-0 text-[#34d399]"
                />
                <XCircle v-else class="h-3.5 w-3.5 shrink-0 text-[#f87171]" />

                <span
                  :class="[
                    'font-semibold',
                    row.autoModState === 'held'
                      ? 'text-[#fbbf24]'
                      : row.autoModState === 'allowed'
                        ? 'text-[#34d399]'
                        : 'text-[#f87171]',
                  ]"
                >
                  AutoMod:
                </span>
                <span class="truncate text-[#b6b3c4]">
                  <template v-if="row.autoModState === 'held'">
                    Held a message for reason: {{ row.reason }}. Allow will post it in chat.
                  </template>
                  <template v-else-if="row.autoModState === 'allowed'">
                    Message allowed by @harbormod and posted to chat.
                  </template>
                  <template v-else> Message denied by @harbormod ({{ row.reason }}). </template>
                </span>
              </div>

              <!-- Allow / Deny inline actions -->
              <div v-if="row.autoModState === 'held'" class="flex shrink-0 items-center gap-1.5">
                <button
                  :ref="(el) => setActionBtnRef(row.uid, 'allow', el)"
                  type="button"
                  :class="[
                    'cursor-pointer rounded px-1.5 py-0.5 text-[11px] font-semibold transition',
                    activeHighlightUid === row.uid && activeHighlightAction === 'allow'
                      ? 'bg-[#a78bfa] text-[#17161c] ring-2 ring-[#a78bfa]/40'
                      : 'text-[#a78bfa] hover:bg-[#a78bfa]/15',
                  ]"
                  @click="resolveAutoMod(row.uid, 'allowed')"
                >
                  Allow
                </button>
                <span class="text-[#686578]">·</span>
                <button
                  :ref="(el) => setActionBtnRef(row.uid, 'deny', el)"
                  type="button"
                  :class="[
                    'cursor-pointer rounded px-1.5 py-0.5 text-[11px] font-semibold transition',
                    activeHighlightUid === row.uid && activeHighlightAction === 'deny'
                      ? 'bg-[#f87171] text-[#17161c] ring-2 ring-[#f87171]/40'
                      : 'text-[#a78bfa] hover:bg-[#f87171]/15 hover:text-[#fca5a5]',
                  ]"
                  @click="resolveAutoMod(row.uid, 'denied')"
                >
                  Deny
                </button>
              </div>
              <span
                v-else
                :class="[
                  'shrink-0 rounded px-1.5 py-0.5 font-mono text-[10px] font-semibold',
                  row.autoModState === 'allowed'
                    ? 'bg-[#34d399]/15 text-[#34d399]'
                    : 'bg-[#f87171]/15 text-[#f87171]',
                ]"
              >
                {{ row.autoModState === 'allowed' ? 'Allowed' : 'Denied' }}
              </span>
            </div>

            <div
              :class="[
                'mt-1.5 flex items-baseline gap-2 border-l-2 pl-2.5 text-[12px]',
                row.autoModState === 'denied'
                  ? 'border-[#f87171]/40 text-[#7d7a8e] line-through'
                  : 'border-[#f59e0b]/70 text-[#ecebf1]',
              ]"
            >
              <span class="font-mono text-[10px] text-[#8d8a9c]">{{ row.time }}</span>
              <span class="font-semibold text-[#e4e2ec]">{{ row.author }}:</span>
              <span class="truncate">{{ row.text }}</span>
            </div>
          </div>

          <!-- DonationAlerts / DonatePay Row -->
          <div
            v-else-if="row.kind === 'donation'"
            class="border-l-2 border-[#f59e0b]/80 bg-[#1e1b18] px-3 py-2"
          >
            <div class="flex items-start gap-2.5">
              <!-- Exact DonationAlerts / DonatePay icon in aligned 24px column -->
              <span
                class="mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#2a2217]"
              >
                <svg
                  v-if="row.provider === 'DonationAlerts'"
                  class="h-4 w-4"
                  viewBox="0 0 24 24"
                  fill="none"
                >
                  <path
                    d="M5.5 4h7.1c4.4 0 7.4 2.8 7.4 7.1 0 4.3-3 7.1-7.4 7.1H9.7l-2.8 2.8V18.2H5.5V4zm3.4 3.1v8h3.5c2.4 0 4.1-1.6 4.1-4s-1.7-4-4.1-4H8.9z"
                    fill="#f57d07"
                  />
                  <rect x="11.1" y="8.4" width="1.9" height="4" rx="0.8" fill="#f57d07" />
                  <circle cx="12.05" cy="14.1" r="1" fill="#f57d07" />
                </svg>
                <svg v-else class="h-4 w-4" viewBox="0 0 24 24" fill="none">
                  <circle cx="12" cy="12" r="9" fill="#22c55e" fill-opacity="0.2" />
                  <path
                    d="M8.5 7h4.6c2.6 0 4.4 1.6 4.4 4s-1.8 4-4.4 4h-2v2.5H8.5V7zm2.6 2.3v3.4h1.9c1.2 0 2-.7 2-1.7s-.8-1.7-2-1.7h-1.9z"
                    fill="#4ade80"
                  />
                </svg>
              </span>

              <div class="min-w-0 flex-1">
                <div class="flex items-baseline justify-between gap-2">
                  <div class="flex items-baseline gap-1.5 text-[12px]">
                    <span class="font-semibold text-white">{{ row.author }}</span>
                    <span
                      :class="[
                        'font-semibold',
                        row.provider === 'DonationAlerts' ? 'text-[#f59e0b]' : 'text-[#4ade80]',
                      ]"
                    >
                      donated {{ row.amount }}
                    </span>
                  </div>
                  <span class="shrink-0 font-mono text-[10px] text-[#8d8a9c]">
                    {{ row.provider }} · {{ row.time }}
                  </span>
                </div>
                <p class="mt-0.5 text-[12px] leading-snug text-[#c6c3d4]">{{ row.text }}</p>
              </div>
            </div>
          </div>

          <!-- Standard Chat Row -->
          <div v-else class="flex items-start gap-2.5 px-3 py-2">
            <!-- Aligned 24px platform icon + avatar -->
            <div class="mt-0.5 flex shrink-0 items-center gap-2">
              <span class="flex w-4 justify-center">
                <svg class="h-3.5 w-3.5 text-[#a970ff]" viewBox="0 0 24 24" fill="currentColor">
                  <path
                    d="M4.3 3 3 6.3v13.4h4.5V22l2.3-2.3h3.6l6.6-6.6V3H4.3zm14.1 9.4-2.7 2.7h-4.5l-2.3 2.3v-2.3H6.2V4.8h12.2v7.6z"
                  />
                  <path d="M14.7 7.6h1.6v4.6h-1.6zM10.4 7.6H12v4.6h-1.6z" />
                </svg>
              </span>
              <span
                class="flex h-6 w-6 items-center justify-center rounded-full text-[10px] font-bold"
                :style="{ backgroundColor: row.avatarBg, color: row.avatarText }"
              >
                {{ row.initial }}
              </span>
            </div>

            <div class="min-w-0 flex-1">
              <div class="flex items-baseline gap-2">
                <span class="text-[12px] font-semibold" :style="{ color: row.authorColor }">
                  {{ row.author }}
                </span>
                <span class="font-mono text-[10px] text-[#7b788b]">{{ row.time }}</span>
              </div>
              <p class="mt-0.5 text-[12px] leading-snug text-[#ecebf1]">{{ row.text }}</p>
            </div>
          </div>
        </div>
      </TransitionGroup>
    </div>

    <!-- Bottom Composer -->
    <div class="shrink-0 border-t border-[#2f2d39] bg-[#191820] p-2">
      <div
        class="flex items-center gap-2 rounded-lg border border-[#2f2d39] bg-[#121116] px-2.5 py-1.5 text-xs text-[#7b788b]"
      >
        <span
          class="flex h-5 w-5 shrink-0 items-center justify-center rounded bg-[#25232e] text-[#a970ff]"
        >
          <svg class="h-3 w-3" viewBox="0 0 24 24" fill="currentColor">
            <path
              d="M4.3 3 3 6.3v13.4h4.5V22l2.3-2.3h3.6l6.6-6.6V3H4.3zm14.1 9.4-2.7 2.7h-4.5l-2.3 2.3v-2.3H6.2V4.8h12.2v7.6z"
            />
          </svg>
        </span>
        <span>Send a message...</span>
        <Smile class="ml-auto h-3.5 w-3.5 text-[#7b788b]" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.mod-cursor {
  transition:
    transform 0.62s cubic-bezier(0.22, 1, 0.36, 1),
    opacity 0.22s ease;
}

.mod-cursor-ripple {
  animation: mod-cursor-ripple-out 0.34s ease-out forwards;
}

@keyframes mod-cursor-ripple-out {
  from {
    opacity: 0.9;
    transform: scale(0.45);
  }
  to {
    opacity: 0;
    transform: scale(1.6);
  }
}

.mod-msg-enter-active {
  transition:
    opacity 0.24s ease-out,
    transform 0.24s ease-out;
}

.mod-msg-enter-from {
  opacity: 0;
  transform: translateY(6px);
}
</style>
