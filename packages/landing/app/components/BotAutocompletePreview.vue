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
import { computed, onUnmounted, ref, watch } from 'vue'

import { usePreviewVisibility } from '~/composables/usePreviewVisibility'

interface BotCommandItem {
  command: string
  description: string
  botName: string
  badgeClass: string
  botColor: string
  botInitial: string
  botBg: string
  botFg: string
  replyText: string
}

interface BotChatMessage {
  uid: number
  initial: string
  avatarBg: string
  avatarText: string
  author: string
  authorColor: string
  time: string
  text: string
  isBot?: boolean
}

const COMMANDS: BotCommandItem[] = [
  {
    command: '!song',
    description: 'Show currently playing track',
    botName: 'Twir',
    badgeClass: 'border-brand/40 bg-brand/15 text-brand-soft',
    botColor: '#a78bfa',
    botInitial: 'T',
    botBg: '#5d58f5',
    botFg: '#ffffff',
    replyText: 'Now playing: Lofi Harbor — Midnight Lighthouse (2:14 / 3:40)',
  },
  {
    command: '!so',
    description: 'Shoutout another streamer',
    botName: 'JeetBot',
    badgeClass: 'border-brand-blue/35 bg-brand-blue/15 text-[#7cc0ff]',
    botColor: '#60a5fa',
    botInitial: 'J',
    botBg: '#1f84fc',
    botFg: '#ffffff',
    replyText: 'Go check out @nightshift — last seen playing Hades II!',
  },
  {
    command: '!schedule',
    description: 'Upcoming stream times',
    botName: 'Fossabot',
    badgeClass: 'border-twitch/35 bg-twitch/15 text-[#c9a8ff]',
    botColor: '#c084fc',
    botInitial: 'F',
    botBg: '#7c3aed',
    botFg: '#ffffff',
    replyText: 'Next stream: Thursday 19:00 UTC — Harbor Docks Finale!',
  },
  {
    command: '!socials',
    description: 'Discord, YouTube & links',
    botName: 'Nightbot',
    badgeClass: 'border-white/15 bg-white/[0.06] text-ink-secondary',
    botColor: '#94a3b8',
    botInitial: 'N',
    botBg: '#334155',
    botFg: '#f8fafc',
    replyText: 'Discord: discord.gg/pixelharbor · YouTube: @pixelharbor',
  },
  {
    command: '#weather',
    description: 'Check local weather forecast',
    botName: 'PotatBotat',
    badgeClass: 'border-warning/35 bg-warning/15 text-[#fcd34d]',
    botColor: '#fbbf24',
    botInitial: 'P',
    botBg: '#d97706',
    botFg: '#fffbeb',
    replyText: 'Reykjavik: 7°C, clear night sky, light harbor breeze.',
  },
  {
    command: '$ping',
    description: 'Check bot latency & uptime',
    botName: 'Supibot',
    badgeClass: 'border-success/35 bg-success/15 text-[#59f3a6]',
    botColor: '#34d399',
    botInitial: 'S',
    botBg: '#059669',
    botFg: '#ecfdf5',
    replyText: 'Pong! Latency: 18ms · Uptime: 14d 6h 22m.',
  },
]

const INITIAL_CHAT: Array<Omit<BotChatMessage, 'uid'>> = [
  {
    initial: 'J',
    avatarBg: '#d8b4fe',
    avatarText: '#3b0764',
    author: 'juniper',
    authorColor: '#c4b5fd',
    time: '20:44:02',
    text: 'Wait, what track is playing right now? Sounds so chill!',
  },
  {
    initial: 'M',
    avatarBg: '#86efac',
    avatarText: '#14532d',
    author: 'moss',
    authorColor: '#86efac',
    time: '20:44:10',
    text: 'Try typing !s — TwirChat autocompletes all channel bots.',
  },
  {
    initial: 'R',
    avatarBg: '#93c5fd',
    avatarText: '#1e3a8a',
    author: 'reed',
    authorColor: '#7dd3fc',
    time: '20:44:18',
    text: 'Even # and $ commands from PotatBotat and Supibot show up!',
  },
]

interface DemoScenario {
  typedPrefix: string
  command: string
}

const DEMO_SCENARIOS: DemoScenario[] = [
  { typedPrefix: '!s', command: '!song' },
  { typedPrefix: '#w', command: '#weather' },
  { typedPrefix: '$p', command: '$ping' },
  { typedPrefix: '!so', command: '!so' },
]

const MAX_MESSAGES = 8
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
  INITIAL_CHAT.map((msg) => ({
    ...msg,
    uid: nextUid++,
  })),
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
    initial: 'P',
    avatarBg: '#c4b5fd',
    avatarText: '#2e1065',
    author: 'pixelharbor',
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

  // Type prefix character by character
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

  // Press Tab to complete
  scheduleLater(() => {
    tabPressed.value = true
    inputText.value = targetItem.command
    scheduleLater(() => {
      tabPressed.value = false
    }, 320)
  }, afterTypeMs)

  // Send command & show bot reply
  scheduleLater(() => {
    popupOpen.value = false
    inputText.value = ''
    sendCommand(targetItem)
  }, afterTypeMs + 750)

  // Schedule next cycle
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
    class="flex h-full min-h-[430px] flex-col overflow-hidden rounded-2xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_24px_70px_-28px_rgba(0,0,0,0.9)] select-none [overflow-anchor:none]"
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

        <div class="ml-1 flex items-center gap-1.5 px-2 text-[11px] text-[#9896a8]">
          <Home class="h-3.5 w-3.5" />
          <span class="hidden sm:inline">My channels</span>
        </div>

        <div
          class="flex h-10 items-center gap-1.5 border-b-2 border-[#a78bfa] bg-[#25232e] px-2.5 text-[11px] font-medium text-white"
        >
          <span>#pixelharbor</span>
        </div>

        <Plus class="ml-1 h-3.5 w-3.5 text-[#9896a8]" />
      </div>

      <div class="flex items-center gap-2 text-[#8d8a9c]">
        <Clock class="hidden h-3 w-3 sm:block" />
        <SlidersHorizontal class="hidden h-3 w-3 sm:block" />
        <Search class="h-3 w-3" />
        <Bell class="h-3 w-3" />
        <Pause class="h-3 w-3" />
        <Users class="hidden h-3 w-3 sm:block" />
        <MoreVertical class="h-3 w-3" />
      </div>
    </div>

    <!-- Live Chat Feed + Floating Autocomplete Popover -->
    <div class="relative min-h-[330px] flex-1 overflow-hidden bg-[#17161c]">
      <TransitionGroup name="bot-msg" tag="div" class="absolute inset-x-0 bottom-0 flex flex-col">
        <div
          v-for="msg in messages"
          :key="msg.uid"
          class="flex items-start gap-2.5 border-t border-white/[0.045] px-3 py-2 first:border-t-0"
        >
          <span
            class="mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-[10px] font-bold"
            :style="{ backgroundColor: msg.avatarBg, color: msg.avatarText }"
          >
            {{ msg.initial }}
          </span>
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1.5">
              <span
                v-if="msg.isBot"
                class="rounded bg-[#a78bfa]/20 px-1 py-0.5 font-mono text-[9px] font-bold text-[#c4b5fd]"
              >
                BOT
              </span>
              <span class="text-[12px] font-semibold" :style="{ color: msg.authorColor }">
                {{ msg.author }}
              </span>
              <span class="font-mono text-[10px] text-[#7b788b]">{{ msg.time }}</span>
            </div>
            <p class="mt-0.5 text-[12px] leading-snug text-[#ecebf1]">{{ msg.text }}</p>
          </div>
        </div>
      </TransitionGroup>

      <!-- Floating Composer Autocomplete Popover -->
      <Transition name="bot-pop">
        <div
          v-if="popupOpen"
          class="absolute inset-x-2.5 bottom-2 z-20 overflow-hidden rounded-xl border border-[#3a3748] bg-[#1f1e26]/98 shadow-[0_18px_48px_-12px_rgba(0,0,0,0.95)] backdrop-blur-sm"
        >
          <div
            class="flex items-center justify-between border-b border-white/[0.06] bg-[#191820] px-3 py-1.5 text-[10px] text-[#9896a8]"
          >
            <span>Bot commands · #pixelharbor</span>
            <span
              :class="[
                'rounded px-1.5 py-0.5 font-mono text-[9.5px] transition-colors',
                tabPressed ? 'bg-[#a78bfa] text-[#17161c]' : 'bg-white/[0.06] text-[#b4b0c7]',
              ]"
            >
              Tab to complete
            </span>
          </div>

          <div class="divide-y divide-white/[0.045] text-xs">
            <button
              v-for="item in filteredCommands"
              :key="item.command"
              type="button"
              :class="[
                'flex w-full cursor-pointer items-center justify-between gap-3 px-3 py-2 text-left transition-colors',
                activeCommand === item.command ? 'bg-[#a78bfa]/18' : 'hover:bg-white/[0.04]',
              ]"
              @click="selectManualCommand(item)"
            >
              <div class="flex min-w-0 items-center gap-2">
                <span
                  :class="[
                    'font-mono font-semibold',
                    activeCommand === item.command ? 'text-white' : 'text-[#ecebf1]',
                  ]"
                >
                  {{ item.command }}
                </span>
                <span class="truncate text-[11px] text-[#9896a8]">{{ item.description }}</span>
              </div>
              <span
                :class="[
                  'shrink-0 rounded-md border px-2 py-0.5 font-mono text-[10px] font-medium',
                  item.badgeClass,
                ]"
              >
                {{ item.botName }}
              </span>
            </button>
          </div>
        </div>
      </Transition>
    </div>

    <!-- Bottom Composer Input -->
    <div class="shrink-0 border-t border-[#2f2d39] bg-[#191820] p-2">
      <div
        :class="[
          'flex h-9 items-center gap-2 rounded-lg border bg-[#121116] px-2.5 text-xs transition-colors',
          popupOpen ? 'border-[#a78bfa]/65' : 'border-[#2f2d39]',
        ]"
      >
        <span
          class="flex h-5 w-5 shrink-0 items-center justify-center rounded bg-[#25232e] text-[#a970ff]"
        >
          <svg class="h-3 w-3" viewBox="0 0 24 24" fill="currentColor">
            <path
              d="M4.3 3 3 6.3v13.4h4.5V22l2.3-2.3h3.6l6.6-6.6V3H4.3zm14.1 9.4-2.7 2.7h-4.5l-2.3 2.3v-2.3H6.2V4.8h12.2v7.6z"
            />
            <path d="M14.7 7.6h1.6v4.6h-1.6zM10.4 7.6H12v4.6h-1.6z" />
          </svg>
        </span>

        <div class="flex min-w-0 flex-1 items-center">
          <template v-if="inputText">
            <span class="font-mono text-xs text-white">{{ inputText }}</span>
            <span class="ml-0.5 inline-block h-3.5 w-[1.5px] animate-pulse bg-[#a78bfa]" />
          </template>
          <span v-else class="text-[#7b788b]">Type !, # or $ for bot commands...</span>
        </div>

        <Smile class="h-3.5 w-3.5 shrink-0 text-[#7b788b]" />
      </div>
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
