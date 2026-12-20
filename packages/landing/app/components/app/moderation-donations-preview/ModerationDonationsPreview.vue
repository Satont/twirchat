<script setup lang="ts">
import {
  AlertTriangle,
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

import { INITIAL_ROWS, MAX_ROWS, STREAM_SCRIPT } from './consts'
import type { ModFeedRow } from './types'
import { AutoModState, RowKind } from './types'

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
  INITIAL_ROWS.map((row) => Object.assign({}, row, { uid: nextUid++ })),
)

const msgRate = ref('0.6 msg/s')
const activeHighlightUid = ref<number | null>(null)
const activeHighlightAction = ref<'allow' | 'deny' | null>(null)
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

function resolveAutoMod(uid: number, decision: AutoModState.Allowed | AutoModState.Denied): void {
  rows.value = rows.value.map((row) =>
    row.uid === uid && row.kind === RowKind.Automod ? { ...row, autoModState: decision } : row,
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
    if (!target || target.autoModState !== AutoModState.Held) return

    const win = windowRef.value
    if (win) {
      const rect = win.getBoundingClientRect()
      cursorX.value = Math.round(rect.width * 0.55)
      cursorY.value = Math.round(rect.height * 0.72)
    }
    cursorVisible.value = true
    rippleColor.value = action
    scheduleLater(() => {
      moveCursorToButton(uid, action)
      scheduleLater(() => {
        const current = rows.value.find((r) => r.uid === uid)
        if (!current || current.autoModState !== AutoModState.Held) {
          cursorVisible.value = false
          return
        }
        moveCursorToButton(uid, action)
        activeHighlightUid.value = uid
        activeHighlightAction.value = action
        scheduleLater(() => {
          cursorClicking.value = true
          rippleActive.value = true
          const stillHeld = rows.value.find((r) => r.uid === uid)
          if (stillHeld && stillHeld.autoModState === AutoModState.Held) {
            resolveAutoMod(uid, shouldAllow ? AutoModState.Allowed : AutoModState.Denied)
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

  if (newRow.kind === RowKind.Automod) {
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
  const heldRow = rows.value.find(
    (r) => r.kind === RowKind.Automod && r.autoModState === AutoModState.Held,
  )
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
    <div class="relative min-h-[380px] flex-1 overflow-hidden bg-[#17161c]">
      <TransitionGroup name="mod-msg" tag="div" class="absolute inset-x-0 bottom-0 flex flex-col">
        <div v-for="row in rows" :key="row.uid" class="border-t border-white/4.5 first:border-t-0">
          <div
            v-if="row.kind === RowKind.Automod"
            :class="[
              'flex w-full flex-col gap-1 px-3 py-1.5 transition-colors duration-200',
              row.autoModState === AutoModState.Held ? 'bg-[#f59e0b]/6' : 'bg-transparent',
            ]"
          >
            <div class="flex items-center justify-between gap-3 text-[12px]">
              <div class="flex min-w-0 flex-1 items-center gap-1.5">
                <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-[#fbbf24]" />
                <span class="font-bold text-[#ecebf1]">AutoMod:</span>
                <span
                  :class="[
                    'truncate',
                    row.autoModState === AutoModState.Held
                      ? 'text-[#9896a8]'
                      : row.autoModState === AutoModState.Allowed
                        ? 'font-semibold text-[#22c55e]'
                        : 'font-semibold text-[#ef4444]',
                  ]"
                >
                  <template v-if="row.autoModState === AutoModState.Held">
                    Held a message for reason: {{ row.reason }}. Allow will post it in chat.
                  </template>
                  <template v-else-if="row.autoModState === AutoModState.Allowed">
                    Allowed by @harbormod
                  </template>
                  <template v-else> Denied by @harbormod </template>
                </span>
              </div>
              <div
                v-if="row.autoModState === AutoModState.Held"
                class="flex shrink-0 items-center gap-1.5"
              >
                <button
                  :ref="(el) => setActionBtnRef(row.uid, 'allow', el)"
                  type="button"
                  :class="[
                    'cursor-pointer rounded px-1 text-[11px] font-bold transition',
                    activeHighlightUid === row.uid && activeHighlightAction === 'allow'
                      ? 'bg-[#a78bfa]/25 text-[#c4b5fd]'
                      : 'text-[#a78bfa] hover:opacity-80',
                  ]"
                  @click="resolveAutoMod(row.uid, AutoModState.Allowed)"
                >
                  Allow
                </button>
                <span class="text-[11px] text-[#9896a8]">•</span>
                <button
                  :ref="(el) => setActionBtnRef(row.uid, 'deny', el)"
                  type="button"
                  :class="[
                    'cursor-pointer rounded px-1 text-[11px] font-bold transition',
                    activeHighlightUid === row.uid && activeHighlightAction === 'deny'
                      ? 'bg-[#ef4444]/25 text-[#fca5a5]'
                      : 'text-[#a78bfa] hover:opacity-80',
                  ]"
                  @click="resolveAutoMod(row.uid, AutoModState.Denied)"
                >
                  Deny
                </button>
              </div>
            </div>

            <div
              :class="[
                'ml-1 flex items-baseline gap-1.5 border-l-2 pl-2 text-[12px] transition-opacity duration-200',
                row.autoModState === AutoModState.Held
                  ? 'border-[#f59e0b]/80 text-[#ecebf1]'
                  : row.autoModState === AutoModState.Allowed
                    ? 'border-[#22c55e]/80 text-[#ecebf1] opacity-65'
                    : 'border-[#ef4444]/80 text-[#ecebf1] opacity-65',
              ]"
            >
              <span class="font-mono text-[10.5px] text-[#9896a8]">{{ row.time }}</span>
              <span class="font-bold text-[#ecebf1]">{{ row.author }}:</span>
              <span class="truncate">{{ row.text }}</span>
            </div>
          </div>
          <div
            v-else-if="row.kind === RowKind.Donation"
            class="flex items-start gap-2 bg-[#1c1b22] px-3 py-2"
          >
            <span
              class="mt-0.5 flex h-[26px] w-[26px] shrink-0 items-center justify-center rounded-md bg-[#26242f]"
            >
              <svg
                v-if="row.provider === 'DonationAlerts'"
                class="h-[18px] w-[18px]"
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
              <svg v-else class="h-[18px] w-[18px]" viewBox="0 0 24 24" fill="none">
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
                  <span class="font-bold text-[#ecebf1]">{{ row.author }}</span>
                  <span
                    :class="[
                      'font-semibold',
                      row.provider === 'DonationAlerts' ? 'text-[#f57d07]' : 'text-[#4ade80]',
                    ]"
                  >
                    donated {{ row.amount }}
                  </span>
                </div>
                <span class="shrink-0 font-mono text-[10.5px] text-[#9896a8]">
                  {{ row.provider }} · {{ row.time }}
                </span>
              </div>
              <p class="mt-0.5 text-[12px] leading-snug text-[#9896a8]">{{ row.text }}</p>
            </div>
          </div>
          <div v-else class="flex items-start gap-2.5 px-3 py-2">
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
