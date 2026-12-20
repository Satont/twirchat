<script setup lang="ts">
import {
  Bell,
  Check,
  Clock,
  Globe,
  GripVertical,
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

import {
  ACCOUNTS,
  LEFT_LINES,
  LEFT_SCRIPT,
  MAX_VISIBLE,
  PANE_SIDES,
  RIGHT_LINES,
  RIGHT_SCRIPT,
} from './consts'
import type { AccountHandle, SplitChatMessage, SplitChatMessageTemplate } from './types'
import { PaneSide } from './types'
import { formatTime, getAccount } from './utils'

let nextUid = 1
let leftClockSec = 20 * 3600 + 42 * 60
let rightClockSec = 20 * 3600 + 42 * 60 + 2

function makeMsg(side: PaneSide, tpl: SplitChatMessageTemplate): SplitChatMessage {
  const uid = nextUid++
  const time = formatTime(side === PaneSide.Left ? leftClockSec : rightClockSec)
  if (side === PaneSide.Left) {
    leftClockSec += 5
  } else {
    rightClockSec += 7
  }
  return { ...tpl, uid, time }
}

const leftMessages = ref<SplitChatMessage[]>([
  ...LEFT_SCRIPT.map((tpl) => makeMsg(PaneSide.Left, tpl)),
  ...LEFT_SCRIPT.slice(0, 3).map((tpl) => makeMsg(PaneSide.Left, tpl)),
])
const rightMessages = ref<SplitChatMessage[]>([
  ...RIGHT_SCRIPT.map((tpl) => makeMsg(PaneSide.Right, tpl)),
  ...RIGHT_SCRIPT.slice(0, 3).map((tpl) => makeMsg(PaneSide.Right, tpl)),
])

const leftAccount = ref<AccountHandle>('@pixelharbor')
const rightAccount = ref<AccountHandle>('@harbormod')
const openPicker = ref<PaneSide | null>(null)
const leftDraft = ref('')
const rightDraft = ref('')
const activeTypingPane = ref<PaneSide | null>(null)
const paused = ref(false)

let leftScriptIndex = 3
let rightScriptIndex = 3
let leftLineIdx = 0
let rightLineIdx = 0
const rootRef = ref<HTMLElement | null>(null)
const isVisible = usePreviewVisibility(rootRef)

let turnSide: PaneSide = PaneSide.Left
let disposed = false
let runGeneration = 0
let leftTimer: ReturnType<typeof setInterval> | null = null
let rightStartTimer: ReturnType<typeof setTimeout> | null = null
let rightTimer: ReturnType<typeof setInterval> | null = null

function pushMessage(side: PaneSide, msg: SplitChatMessage): void {
  const target = side === PaneSide.Left ? leftMessages : rightMessages
  const next = [...target.value, msg]
  target.value = next.length > MAX_VISIBLE ? next.slice(next.length - MAX_VISIBLE) : next
}

function isRunning(gen: number): boolean {
  return !disposed && gen === runGeneration
}

function waitMs(ms: number, gen: number): Promise<boolean> {
  return new Promise((resolve) => {
    const start = Date.now()
    const tick = (): void => {
      if (!isRunning(gen)) {
        resolve(false)
        return
      }
      if (paused.value || openPicker.value !== null) {
        setTimeout(tick, 180)
        return
      }
      const elapsed = Date.now() - start
      if (elapsed >= ms) {
        resolve(true)
        return
      }
      setTimeout(tick, Math.min(80, ms - elapsed))
    }
    setTimeout(tick, Math.min(80, ms))
  })
}

async function typeDraft(
  line: string,
  targetDraft: { value: string },
  gen: number,
): Promise<boolean> {
  const chars = Array.from(line)
  const typeNext = async (index: number): Promise<boolean> => {
    if (index >= chars.length) return true
    if (!isRunning(gen)) return false
    targetDraft.value = chars.slice(0, index + 1).join('')
    const ch = chars[index] ?? ''
    const delay = ch === ' ' ? 65 : 44
    if (!(await waitMs(delay, gen))) return false
    return typeNext(index + 1)
  }
  return typeNext(0)
}

async function runPaneTypingLoop(gen: number): Promise<void> {
  if (!(await waitMs(1500, gen))) return

  const runStep = async (): Promise<void> => {
    if (!isRunning(gen)) return
    const side = turnSide
    turnSide = turnSide === PaneSide.Left ? PaneSide.Right : PaneSide.Left
    const line =
      side === PaneSide.Left
        ? LEFT_LINES[leftLineIdx++ % LEFT_LINES.length]
        : RIGHT_LINES[rightLineIdx++ % RIGHT_LINES.length]

    if (!line) return

    activeTypingPane.value = side
    const targetDraft = side === PaneSide.Left ? leftDraft : rightDraft
    targetDraft.value = ''

    if (!(await typeDraft(line, targetDraft, gen))) return
    if (!(await waitMs(340, gen))) return

    const acc = getAccount(side === PaneSide.Left ? leftAccount.value : rightAccount.value)
    pushMessage(
      side,
      makeMsg(side, {
        initial: acc.initial,
        avatarBg: acc.avatarBg,
        avatarText: acc.avatarText,
        author: acc.handle.slice(1),
        authorColor: acc.authorColor,
        isMod: acc.isMod,
        text: line,
      }),
    )

    targetDraft.value = ''
    activeTypingPane.value = null

    if (!(await waitMs(2200, gen))) return
    await runStep()
  }

  await runStep()
}

function togglePicker(side: PaneSide): void {
  openPicker.value = openPicker.value === side ? null : side
}

function chooseAccount(side: PaneSide, handle: AccountHandle): void {
  if (side === PaneSide.Left) {
    leftAccount.value = handle
  } else {
    rightAccount.value = handle
  }
  openPicker.value = null
}

function stopAnimations(): void {
  runGeneration += 1
  if (leftTimer !== null) {
    clearInterval(leftTimer)
    leftTimer = null
  }
  if (rightStartTimer !== null) {
    clearTimeout(rightStartTimer)
    rightStartTimer = null
  }
  if (rightTimer !== null) {
    clearInterval(rightTimer)
    rightTimer = null
  }
  leftDraft.value = ''
  rightDraft.value = ''
  activeTypingPane.value = null
}

function startAnimations(): void {
  if (disposed || leftTimer !== null) return
  const gen = runGeneration
  leftTimer = setInterval(() => {
    if (paused.value || openPicker.value !== null) return
    const tpl = LEFT_SCRIPT[leftScriptIndex++ % LEFT_SCRIPT.length]
    if (tpl) pushMessage(PaneSide.Left, makeMsg(PaneSide.Left, tpl))
  }, 2400)

  rightStartTimer = setTimeout(() => {
    if (disposed || gen !== runGeneration) return
    rightTimer = setInterval(() => {
      if (paused.value || openPicker.value !== null) return
      const tpl = RIGHT_SCRIPT[rightScriptIndex++ % RIGHT_SCRIPT.length]
      if (tpl) pushMessage(PaneSide.Right, makeMsg(PaneSide.Right, tpl))
    }, 3150)
  }, 1100)

  runPaneTypingLoop(gen).catch(() => {})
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
    ref="rootRef"
    class="flex h-full flex-col overflow-hidden rounded-2xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_24px_70px_-28px_rgba(0,0,0,0.9)] select-none [overflow-anchor:none]"
    @mouseenter="paused = true"
    @mouseleave="paused = false"
  >
    <div
      class="flex h-10 shrink-0 items-center justify-between border-b border-[#2f2d39] bg-[#121116] px-2"
    >
      <div class="flex min-w-0 items-center gap-1">
        <div class="flex items-center gap-0.5 pr-1">
          <span
            class="inline-flex h-7 w-7 items-center justify-center rounded-md bg-[#a78bfa]/15 text-[#a78bfa]"
          >
            <MessageSquare class="h-3.5 w-3.5" />
          </span>
          <span
            class="relative inline-flex h-7 w-7 items-center justify-center rounded-md text-white/45"
          >
            <Globe class="h-3.5 w-3.5" />
            <span
              class="absolute top-1 right-0.5 inline-flex h-3 min-w-3 items-center justify-center rounded-full bg-[#22c55e] px-0.5 text-[8px] font-bold text-[#052e16]"
            >
              3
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

        <div class="hidden items-center gap-1.5 px-2 text-xs text-[#9896a8] sm:flex">
          <Home class="h-3.5 w-3.5" />
          <span>My channels</span>
        </div>

        <div
          class="flex h-10 items-center gap-1.5 border-b-2 border-[#a78bfa] bg-[#1c1b22] px-2.5 text-xs font-medium text-[#ecebf1]"
        >
          <svg class="h-3 w-3 text-[#9146ff]" viewBox="0 0 24 24" fill="currentColor">
            <path
              d="M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z"
            />
          </svg>
          <span>Live workspace</span>
          <span class="text-[11px] text-[#9896a8]">1.7K</span>
        </div>

        <span class="inline-flex h-7 w-6 items-center justify-center text-white/45">
          <Plus class="h-3.5 w-3.5" />
        </span>
      </div>

      <div class="hidden items-center gap-1 pr-1.5 text-[11px] text-white/45 sm:flex">
        <Search class="h-3 w-3" />
        <span>Search all</span>
      </div>
    </div>
    <div
      class="grid min-h-0 flex-1 grid-cols-1 divide-y divide-[#2f2d39] sm:grid-cols-2 sm:divide-x sm:divide-y-0"
    >
      <div v-for="side in PANE_SIDES" :key="side" class="relative flex min-h-0 flex-col">
        <div class="relative border-b border-[#2f2d39] bg-[#17161c] px-2.5 py-2">
          <div class="flex items-center justify-between gap-1.5">
            <div class="flex min-w-0 items-center gap-1.5 text-[11px]">
              <GripVertical class="h-3 w-3 shrink-0 text-white/25" />
              <span class="h-1.5 w-1.5 shrink-0 rounded-full bg-[#22c55e]" />
              <svg
                v-if="side === PaneSide.Left"
                class="h-3 w-3 shrink-0 text-[#9146ff]"
                viewBox="0 0 24 24"
                fill="currentColor"
              >
                <path
                  d="M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z"
                />
              </svg>
              <svg
                v-else
                class="h-3 w-3 shrink-0 text-[#53fc18]"
                viewBox="0 0 24 24"
                fill="currentColor"
              >
                <path
                  d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
                />
              </svg>
              <span class="truncate font-semibold tracking-wide text-[#ecebf1]">
                {{ side === PaneSide.Left ? 'PIXELHARBOR' : 'NIGHTSHIFT' }}
              </span>
            </div>

            <button
              type="button"
              class="inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-full border border-[#a78bfa]/35 bg-[#1c1b22] px-2 py-0.5 text-[10.5px] font-medium text-[#ecebf1] transition hover:border-[#a78bfa]"
              @click="togglePicker(side)"
            >
              <span
                class="inline-flex h-3.5 w-3.5 items-center justify-center rounded-full text-[8px] font-bold"
                :style="{
                  backgroundColor: getAccount(side === PaneSide.Left ? leftAccount : rightAccount)
                    .avatarBg,
                  color: getAccount(side === PaneSide.Left ? leftAccount : rightAccount).avatarText,
                }"
              >
                {{ getAccount(side === PaneSide.Left ? leftAccount : rightAccount).initial }}
              </span>
              <span>{{ side === PaneSide.Left ? leftAccount : rightAccount }}</span>
            </button>
          </div>

          <div class="mt-1.5 flex items-center gap-2 text-[10px] text-[#9896a8]">
            <span class="font-mono">{{
              side === PaneSide.Left ? '1.3K · Art' : '386 · Gaming'
            }}</span>
            <Clock class="h-2.5 w-2.5" />
            <SlidersHorizontal class="h-2.5 w-2.5" />
            <Search class="h-2.5 w-2.5" />
            <Bell class="h-2.5 w-2.5" />
            <Pause class="h-2.5 w-2.5" />
            <Users class="h-2.5 w-2.5" />
            <MoreVertical class="ml-auto h-2.5 w-2.5" />
          </div>
          <div
            v-if="openPicker === side"
            class="absolute top-10 right-2.5 z-20 w-48 overflow-hidden rounded-xl border border-[#34323f] bg-[#1f1e26] py-1 shadow-[0_16px_40px_-10px_rgba(0,0,0,0.9)]"
          >
            <div class="px-3 py-1.5 text-[10px] font-medium text-[#9896a8]">
              Send in {{ side === PaneSide.Left ? 'PixelHarbor' : 'NightShift' }} as
            </div>
            <button
              v-for="acc in ACCOUNTS"
              :key="acc.handle"
              type="button"
              class="flex w-full cursor-pointer items-center justify-between gap-2 px-3 py-1.5 text-left text-xs transition hover:bg-white/6"
              :class="
                (side === PaneSide.Left ? leftAccount : rightAccount) === acc.handle
                  ? 'bg-[#a78bfa]/15 text-white'
                  : 'text-[#ecebf1]'
              "
              @click="chooseAccount(side, acc.handle)"
            >
              <div class="flex min-w-0 items-center gap-2">
                <span
                  class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[10px] font-bold"
                  :style="{ backgroundColor: acc.avatarBg, color: acc.avatarText }"
                >
                  {{ acc.initial }}
                </span>
                <div class="min-w-0">
                  <div class="truncate text-[11.5px] font-medium">{{ acc.handle }}</div>
                  <div v-if="acc.subtitle" class="text-[9.5px] text-[#9896a8]">
                    {{ acc.subtitle }}
                  </div>
                </div>
              </div>
              <Check
                v-if="(side === PaneSide.Left ? leftAccount : rightAccount) === acc.handle"
                class="h-3.5 w-3.5 shrink-0 text-[#a78bfa]"
              />
            </button>
          </div>
        </div>
        <div class="relative min-h-[360px] flex-1 overflow-hidden">
          <div
            class="pointer-events-none absolute inset-x-0 top-0 z-10 h-5 bg-gradient-to-b from-[#17161c] to-transparent"
          />
          <TransitionGroup
            name="split-msg"
            tag="div"
            class="absolute inset-x-0 bottom-0 flex flex-col"
          >
            <div
              v-for="msg in side === PaneSide.Left ? leftMessages : rightMessages"
              :key="msg.uid"
              class="flex shrink-0 items-start gap-2 border-t border-white/4.5 px-2.5 py-1.5 first:border-t-0"
            >
              <span
                class="mt-0.5 inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-[10px] font-semibold"
                :style="{ backgroundColor: msg.avatarBg, color: msg.avatarText }"
              >
                {{ msg.initial }}
              </span>
              <div class="min-w-0 flex-1">
                <div class="flex items-baseline gap-1.5">
                  <span
                    v-if="msg.isMod"
                    class="rounded bg-[#22c55e]/20 px-1 py-0 text-[9px] font-bold text-[#53fc18]"
                  >
                    MOD
                  </span>
                  <span
                    class="truncate text-[12px] font-semibold"
                    :style="{ color: msg.authorColor }"
                  >
                    {{ msg.author }}
                  </span>
                  <span class="text-[10px] text-[#9896a8]">{{ msg.time }}</span>
                </div>
                <p class="mt-0.5 text-[12px] leading-[1.35] text-[#ecebf1]">{{ msg.text }}</p>
              </div>
            </div>
          </TransitionGroup>
        </div>
        <div class="shrink-0 border-t border-[#2f2d39] bg-[#1c1b22] p-2">
          <div
            :class="[
              'flex items-center gap-1.5 rounded-md border bg-[#17161c] px-2 py-1.5 transition-colors duration-200',
              activeTypingPane === side
                ? side === PaneSide.Right
                  ? 'border-[#53fc18]/60'
                  : 'border-[#a78bfa]/65'
                : 'border-[#2f2d39]',
            ]"
          >
            <span
              v-if="side === PaneSide.Left"
              class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded border border-[#a78bfa]/35 bg-[#a78bfa]/12 text-[#a78bfa]"
            >
              <svg class="h-3 w-3" viewBox="0 0 24 24" fill="currentColor">
                <path
                  d="M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z"
                />
              </svg>
            </span>
            <span
              v-else
              class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded border border-[#53fc18]/40 bg-[#53fc18]/12 text-[#53fc18]"
            >
              <svg class="h-3 w-3" viewBox="0 0 24 24" fill="currentColor">
                <path
                  d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z"
                />
              </svg>
            </span>

            <div class="min-w-0 flex-1 overflow-hidden text-[11px] whitespace-nowrap">
              <template v-if="side === PaneSide.Left ? leftDraft : rightDraft">
                <span class="text-[#ecebf1]">{{
                  side === PaneSide.Left ? leftDraft : rightDraft
                }}</span>
                <span
                  class="split-caret ml-0.5 inline-block h-3 w-[1.5px] align-middle"
                  :class="side === PaneSide.Right ? 'bg-[#53fc18]' : 'bg-[#a78bfa]'"
                />
              </template>
              <span v-else class="truncate text-[#9896a8]">
                Message as {{ side === PaneSide.Left ? leftAccount : rightAccount }}...
              </span>
            </div>

            <Smile class="h-3.5 w-3.5 shrink-0 text-[#9896a8]" />
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.split-msg-enter-active {
  transition:
    opacity 0.24s ease-out,
    transform 0.26s cubic-bezier(0.22, 1, 0.36, 1);
}

.split-msg-move {
  transition: transform 0.26s cubic-bezier(0.22, 1, 0.36, 1);
}

.split-msg-enter-from {
  opacity: 0;
  transform: translateY(8px);
}

.split-caret {
  animation: split-caret-blink 0.9s steps(2, start) infinite;
}

@keyframes split-caret-blink {
  to {
    visibility: hidden;
  }
}
</style>
