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
import { computed, onUnmounted, ref, watch } from 'vue'

import { usePreviewVisibility } from '@/composables/app/usePreviewVisibility'

import { COMMANDS, DEMO_SCENARIOS, INITIAL_CHAT, MAX_MESSAGES } from './consts'
import type { BotChatMessage, BotCommandItem } from './types'
let nextUid = 1
let clockSec = 20 * 3600 + 44 * 60 + 24

function nextTime(): string {
  clockSec += 5
  const hh = String(Math.floor(clockSec / 3600) % 24).padStart(2, '0')
  const mm = String(Math.floor((clockSec % 3600) / 60)).padStart(2, '0')
  const ss = String(clockSec % 60).padStart(2, '0')
  return `${hh}:${mm}:${ss}`
}

const messages = ref<BotChatMessage[]>(
  INITIAL_CHAT.map((msg) => Object.assign({}, msg, { uid: nextUid++ })),
)

const inputText = ref('')
const popupOpen = ref(false)
const activeCommand = ref<string>('!song')
const tabPressed = ref(false)
const userInteracted = ref(false)

const filteredCommands = computed<BotCommandItem[]>(() => {
  const q = inputText.value.trim().toLowerCase()
  if (!q) return COMMANDS
  const matches = COMMANDS.filter((item) => item.command.toLowerCase().startsWith(q))
  return matches.length > 0 ? matches : COMMANDS
})

const MENTION_PATTERN = /(@[A-Za-z0-9_]+)/g

function parseMentionSegments(text: string): Array<{ text: string; isMention: boolean }> {
  return text
    .split(MENTION_PATTERN)
    .filter((segment) => segment.length > 0)
    .map((segment) => ({ text: segment, isMention: segment.startsWith('@') }))
}

function appendMessage(msg: Omit<BotChatMessage, 'uid' | 'time'>): void {
  const next = [
    ...messages.value,
    {
      ...msg,
      uid: nextUid++,
      time: nextTime(),
    },
  ]
  messages.value = next.length > MAX_MESSAGES ? next.slice(next.length - MAX_MESSAGES) : next
}

function sendCommand(item: BotCommandItem): void {
  appendMessage({
    initial: 'I',
    avatarBg: '#c4b5fd',
    avatarText: '#2e1065',
    author: 'infybtw',
    authorColor: '#c4b5fd',
    text: item.command,
  })

  scheduleLater(() => {
    appendMessage({
      initial: item.botInitial,
      avatarBg: item.botBg,
      avatarText: item.botFg,
      author: item.botName,
      authorColor: item.botColor,
      text: item.replyText,
      isBot: true,
    })
  }, 420)
}

function selectManualCommand(item: BotCommandItem): void {
  userInteracted.value = true
  clearTimers()
  activeCommand.value = item.command
  inputText.value = item.command
  tabPressed.value = true
  scheduleLater(() => {
    tabPressed.value = false
    popupOpen.value = false
    inputText.value = ''
    sendCommand(item)
  }, 320)
}

const pendingTimers = new Set<ReturnType<typeof setTimeout>>()
let disposed = false

function scheduleLater(fn: () => void, ms: number): void {
  const id = setTimeout(() => {
    pendingTimers.delete(id)
    if (!disposed) fn()
  }, ms)
  pendingTimers.add(id)
}

function clearTimers(): void {
  for (const id of pendingTimers) {
    clearTimeout(id)
  }
  pendingTimers.clear()
}

const rootRef = ref<HTMLElement | null>(null)
const isVisible = usePreviewVisibility(rootRef)

let scenarioIdx = 0

function stopAnimations(): void {
  clearTimers()
  popupOpen.value = false
  inputText.value = ''
  tabPressed.value = false
}

function startAnimations(): void {
  if (disposed || userInteracted.value || pendingTimers.size > 0) return
  scheduleLater(() => {
    runNextScenario()
  }, 500)
}

watch(isVisible, (active) => {
  if (active) {
    startAnimations()
  } else {
    stopAnimations()
  }
})

function runNextScenario(): void {
  if (disposed || userInteracted.value) return
  const scenario = DEMO_SCENARIOS[scenarioIdx % DEMO_SCENARIOS.length]
  scenarioIdx += 1
  if (!scenario) return

  const targetItem = COMMANDS.find((c) => c.command === scenario.command)
  if (!targetItem) return

  inputText.value = ''
  popupOpen.value = false
  const chars = scenario.typedPrefix.split('')
  chars.forEach((ch, idx) => {
    scheduleLater(
      () => {
        inputText.value += ch
        popupOpen.value = true
        activeCommand.value = targetItem.command
      },
      380 + idx * 240,
    )
  })

  const afterTypeMs = 380 + chars.length * 240 + 750
  scheduleLater(() => {
    tabPressed.value = true
    inputText.value = targetItem.command
    scheduleLater(() => {
      tabPressed.value = false
    }, 320)
  }, afterTypeMs)
  scheduleLater(() => {
    popupOpen.value = false
    inputText.value = ''
    sendCommand(targetItem)
  }, afterTypeMs + 750)
  scheduleLater(() => {
    runNextScenario()
  }, afterTypeMs + 2900)
}

onUnmounted(() => {
  disposed = true
  clearTimers()
})
</script>

<template>
  <div
    ref="rootRef"
    class="flex h-full min-h-[430px] flex-col overflow-hidden rounded-2xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_30px_90px_-24px_rgba(0,0,0,0.95),0_10px_40px_-16px_rgba(93,88,245,0.2)] select-none [overflow-anchor:none]"
  >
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
          class="mt-1.5 flex items-center gap-[5px] px-[9px] pt-[5px] pb-1 text-xs font-medium text-[#9896a8]"
        >
          <Home class="h-[13px] w-[13px]" />
          <span class="hidden sm:inline">My channels</span>
        </div>

        <div
          class="relative mt-1.5 flex items-center gap-[5px] rounded-t-[6px] border-b-2 border-[#a78bfa] bg-[#a78bfa]/10 px-[9px] pt-[5px] pb-1 text-xs font-medium text-[#a78bfa]"
        >
          <span class="absolute top-[3px] left-0.5 h-[5px] w-[5px] rounded-full bg-[#a78bfa]" />
          <span>satont</span>
        </div>

        <Plus class="ml-1 h-3.5 w-3.5 text-[#9896a8]" />
      </div>
    </div>
    <div
      class="flex min-h-[34px] shrink-0 items-center justify-between gap-2 border-b border-[#2f2d39] bg-[#17161c] py-1 pr-2 pl-2.5"
    >
      <div class="flex min-w-0 items-center gap-1.5 text-[11px]">
        <span class="h-[7px] w-[7px] shrink-0 rounded-full bg-[#22c55e]" />
        <span class="text-[#9896a8]/60">·</span>
        <span class="font-semibold text-[#22c55e]">1.3K</span>
        <span class="text-[#9896a8]/60">·</span>
        <span class="truncate text-[#9896a8]">Software &amp; Game Dev</span>
      </div>
      <div class="flex items-center gap-2 text-[#9896a8]">
        <Pause class="h-3.5 w-3.5" />
        <Bell class="h-3.5 w-3.5" />
        <MoreVertical class="h-3.5 w-3.5" />
      </div>
    </div>
    <div class="relative min-h-[330px] flex-1 overflow-hidden bg-[#17161c]">
      <TransitionGroup name="bot-msg" tag="div" class="absolute inset-x-0 bottom-0 flex flex-col">
        <div
          v-for="msg in messages"
          :key="msg.uid"
          class="flex items-start gap-2.5 border-t border-white/4.5 px-3 py-2 first:border-t-0"
        >
          <ChatUserAvatar
            :name="msg.author"
            size-class="mt-0.5 h-7 w-7"
            :fallback-bg="msg.avatarBg"
            :fallback-text="msg.avatarText"
          />
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1.5">
              <ChatRoleBadge v-if="msg.isBot" role="bot" />
              <span class="text-[12px] font-semibold" :style="{ color: msg.authorColor }">
                {{ msg.author }}
              </span>
              <span class="font-mono text-[10px] text-[#7b788b]">{{ msg.time }}</span>
            </div>
            <p class="mt-0.5 text-[12px] leading-snug text-[#ecebf1]">
              <template v-for="(segment, idx) in parseMentionSegments(msg.text)" :key="idx">
                <span
                  v-if="segment.isMention"
                  class="inline-flex items-center gap-1 rounded-full border border-white/12 bg-white/[0.06] py-0 pr-2 pl-0.5 align-middle text-[11.5px] font-medium text-[#86efac]"
                >
                  <ChatUserAvatar :name="segment.text" size-class="h-4 w-4" />
                  <span>{{ segment.text }}</span>
                </span>
                <template v-else>{{ segment.text }}</template>
              </template>
            </p>
          </div>
        </div>
      </TransitionGroup>
      <Transition name="bot-pop">
        <div
          v-if="popupOpen"
          class="absolute bottom-1.5 left-2 z-20 w-[336px] max-w-[calc(100%-16px)] overflow-hidden rounded-lg border border-[#2f2d39] bg-[#25242d] p-1 shadow-[0_4px_16px_#00000066]"
        >
          <div class="flex flex-col gap-0.5">
            <button
              v-for="item in filteredCommands"
              :key="item.command"
              type="button"
              :class="[
                'flex h-8 w-full cursor-pointer items-center gap-2 rounded px-2 text-left transition-colors',
                activeCommand === item.command ? 'bg-[#a78bfa]/15' : 'hover:bg-white/5',
              ]"
              @click="selectManualCommand(item)"
            >
              <span class="max-w-[55%] truncate text-[13px] font-semibold text-[#ecebf1]">
                {{ item.command }}
              </span>
              <span class="min-w-0 flex-1 truncate text-[11.5px] text-[#9896a8]">
                {{ item.description }}
              </span>
              <span
                class="shrink-0 rounded-[3px] border border-[#2f2d39] px-1 text-[10px] font-semibold text-[#9896a8]"
              >
                {{ item.botName === 'JeetBot' ? 'jeetbot' : item.botName }}
              </span>
            </button>
          </div>
        </div>
      </Transition>
    </div>
    <div
      class="flex min-h-[38px] shrink-0 items-center gap-1.5 border-t border-[#2f2d39] bg-[#17161c] px-1.5 py-1 text-[13px]"
    >
      <div class="flex shrink-0 items-center border-r border-[#2f2d39] pr-[5px]">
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

      <div class="flex min-w-0 flex-1 items-center">
        <template v-if="inputText">
          <span class="font-mono text-[13px] text-[#ecebf1]">{{ inputText }}</span>
          <span class="ml-0.5 inline-block h-3.5 w-[1.5px] animate-pulse bg-[#a78bfa]" />
        </template>
        <span v-else class="text-[#9896a8]/60">Send a message...</span>
      </div>

      <span class="inline-flex h-7 w-7 shrink-0 items-center justify-center text-[#9896a8]">
        <Smile class="h-4 w-4" />
      </span>
      <span
        class="inline-flex h-7 w-7 shrink-0 items-center justify-center transition-colors"
        :class="inputText ? 'text-[#a78bfa]' : 'text-[#9896a8] opacity-45'"
      >
        <Send class="h-[15px] w-[15px]" />
      </span>
    </div>
  </div>
</template>

<style scoped>
.bot-msg-enter-active {
  transition:
    opacity 0.22s ease-out,
    transform 0.22s ease-out;
}

.bot-msg-enter-from {
  opacity: 0;
  transform: translateY(6px);
}

.bot-pop-enter-active,
.bot-pop-leave-active {
  transition:
    opacity 0.16s ease,
    transform 0.16s ease;
}

.bot-pop-enter-from,
.bot-pop-leave-to {
  opacity: 0;
  transform: translateY(6px) scale(0.98);
}
</style>
