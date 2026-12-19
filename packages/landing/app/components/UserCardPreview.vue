<script setup lang="ts">
import {
  Ban,
  Calendar,
  Check,
  Clock,
  ExternalLink,
  Gift,
  Globe,
  Home,
  MessageSquare,
  Monitor,
  PenLine,
  Pin,
  Plus,
  Search,
  Settings,
  Shield,
  Smile,
  Trash2,
  Users,
} from 'lucide-vue-next'
import { onUnmounted, ref, watch } from 'vue'

import { usePreviewVisibility } from '~/composables/usePreviewVisibility'

type UserCardTab = 'profile' | 'moderation' | 'notes' | 'history'

interface TabItem {
  id: UserCardTab
  label: string
}

const TABS: TabItem[] = [
  { id: 'profile', label: 'Profile' },
  { id: 'moderation', label: 'Actions & moderation' },
  { id: 'notes', label: 'Notes' },
  { id: 'history', label: 'History' },
]

const BG_MESSAGES = [
  {
    initial: 'J',
    bg: '#d8b4fe',
    fg: '#3b0764',
    author: 'juniper',
    color: '#c4b5fd',
    text: 'Good evening! The lighthouse is up first tonight.',
  },
  {
    initial: 'M',
    bg: '#86efac',
    fg: '#14532d',
    author: 'moss',
    color: '#86efac',
    text: 'Try a warmer light at the top.',
  },
  {
    initial: 'R',
    bg: '#93c5fd',
    fg: '#1e3a8a',
    author: 'reed',
    color: '#7dd3fc',
    text: 'The reflections in the water look great already.',
  },
  {
    initial: 'L',
    bg: '#fdba74',
    fg: '#7c2d12',
    author: 'luna',
    color: '#fdba74',
    text: 'Could we put a tiny garden by the stairs?',
  },
  {
    initial: 'J',
    bg: '#d8b4fe',
    fg: '#3b0764',
    author: 'juniper',
    color: '#c4b5fd',
    text: 'Yes! Let’s add it before we wrap up.',
  },
  {
    initial: 'M',
    bg: '#86efac',
    fg: '#14532d',
    author: 'moss',
    color: '#86efac',
    text: 'I have the reference pictures ready.',
  },
  {
    initial: 'L',
    bg: '#fdba74',
    fg: '#7c2d12',
    author: 'luna',
    color: '#fdba74',
    text: 'I can share a color palette too.',
  },
]

const HISTORY_MESSAGES = [
  { time: '20:42:48', text: 'Thanks, luna! Let’s try the bell and a few planters.' },
  { time: '20:42:00', text: 'We’re finishing the lighthouse tonight. What should go by the door?' },
  { time: '20:40:14', text: 'Good evening! The lighthouse is up first tonight.' },
  { time: '20:36:52', text: 'Uploaded the updated dock palette to Discord!' },
]

const TIMEOUT_DURATIONS = ['1m', '10m', '1h', '24h']

const TAB_CYCLE: UserCardTab[] = ['profile', 'history', 'notes', 'moderation']

const activeTab = ref<UserCardTab>('profile')
const isPinned = ref(false)
const userInteracted = ref(false)
const selectedTimeout = ref<string>('10m')

const rootRef = ref<HTMLElement | null>(null)
const isVisible = usePreviewVisibility(rootRef)

let cycleIndex = 0
let cycleTimer: ReturnType<typeof setInterval> | null = null

function selectTab(tab: UserCardTab): void {
  activeTab.value = tab
  userInteracted.value = true
}

function togglePin(): void {
  isPinned.value = !isPinned.value
  userInteracted.value = true
}

function stopAnimations(): void {
  if (cycleTimer !== null) {
    clearInterval(cycleTimer)
    cycleTimer = null
  }
}

function startAnimations(): void {
  if (cycleTimer !== null) return
  cycleTimer = setInterval(() => {
    if (userInteracted.value) return
    cycleIndex = (cycleIndex + 1) % TAB_CYCLE.length
    const nextTab = TAB_CYCLE[cycleIndex]
    if (nextTab) {
      activeTab.value = nextTab
    }
    if (nextTab === 'moderation') {
      isPinned.value = true
    } else if (nextTab === 'profile') {
      isPinned.value = false
    }
  }, 3600)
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
    ref="rootRef"
    class="relative flex h-full min-h-[520px] flex-col overflow-hidden rounded-2xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_24px_70px_-28px_rgba(0,0,0,0.9)] select-none [overflow-anchor:none]"
  >
    <!-- Dimmed Background TwirChat Window -->
    <div
      class="flex h-10 shrink-0 items-center justify-between border-b border-[#2f2d39] bg-[#1c1b22] px-2.5 opacity-60"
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
            3
          </span>
        </span>
        <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
          <Settings class="h-3.5 w-3.5" />
        </span>
        <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
          <Monitor class="h-3.5 w-3.5" />
        </span>
        <div class="ml-1 flex items-center gap-1.5 px-2 text-[11px] text-[#9896a8]">
          <Home class="h-3.5 w-3.5" />
          <span>My channels</span>
        </div>
        <div
          class="flex h-10 items-center gap-1.5 border-b-2 border-[#a78bfa] bg-[#25232e] px-2.5 text-[11px] font-medium text-white"
        >
          <span>PixelHarbor</span>
        </div>
        <Plus class="ml-1 h-3.5 w-3.5 text-[#9896a8]" />
        <div class="ml-1 hidden items-center gap-1 text-[11px] text-[#7b788b] sm:flex">
          <Search class="h-3 w-3" />
          <span>Search all</span>
        </div>
      </div>
    </div>

    <!-- Background chat rows behind card -->
    <div class="relative flex-1 overflow-hidden bg-[#121116]">
      <div class="pointer-events-none flex flex-col opacity-25">
        <div
          v-for="(msg, idx) in BG_MESSAGES"
          :key="idx"
          class="flex items-start gap-2.5 border-t border-white/[0.04] px-3 py-2.5 first:border-t-0"
        >
          <span
            class="flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-[10px] font-bold"
            :style="{ backgroundColor: msg.bg, color: msg.fg }"
          >
            {{ msg.initial }}
          </span>
          <div class="min-w-0">
            <div class="text-[11px] font-semibold" :style="{ color: msg.color }">
              {{ msg.author }}
            </div>
            <div class="truncate text-[11px] text-[#c7c5d3]">{{ msg.text }}</div>
          </div>
        </div>
      </div>

      <!-- Overlay Backdrop + User Card -->
      <div class="absolute inset-0 flex items-center justify-center bg-black/45 p-4">
        <div
          class="flex w-full max-w-[520px] flex-col overflow-hidden rounded-2xl border border-[#34323f] bg-[#1a1921] shadow-[0_24px_60px_-16px_rgba(0,0,0,0.95)]"
        >
          <!-- User Card Purple Header Banner -->
          <div
            class="flex items-center justify-between gap-3 border-b border-white/[0.06] bg-gradient-to-r from-[#4b278a]/80 via-[#311d58]/70 to-[#1f1c2b] px-4 py-3"
          >
            <div class="flex items-center gap-3">
              <div
                class="flex h-12 w-12 shrink-0 items-center justify-center rounded-full border border-[#a78bfa]/45 bg-[#46267d] text-base font-bold text-[#e9d5ff]"
              >
                JU
              </div>
              <div>
                <div class="flex items-center gap-2">
                  <span class="text-sm font-semibold text-white">Juniper</span>
                  <span
                    class="inline-flex items-center gap-1 rounded bg-[#2a233d] px-1.5 py-0.5 text-[9px] font-semibold tracking-wider text-[#d8b4fe]"
                  >
                    TWITCH
                  </span>
                </div>
                <div class="text-xs text-[#b8b3cc]">@juniper</div>
              </div>
            </div>

            <span
              class="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-[#6d45c2] px-3 py-1.5 text-[11px] font-semibold text-white shadow-sm"
            >
              <span>Open channel</span>
              <ExternalLink class="h-3 w-3" />
            </span>
          </div>

          <!-- Alias + Pin Row -->
          <div class="px-4 pt-3">
            <div class="rounded-xl border border-white/[0.07] bg-[#211f2a]/70 p-2.5">
              <div class="flex items-center gap-2">
                <span
                  class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]"
                >
                  <PenLine class="h-3.5 w-3.5" />
                </span>
                <div class="min-w-0 flex-1">
                  <div class="text-[11px] font-semibold text-white">Display alias</div>
                </div>
                <div
                  class="flex items-center gap-1.5 rounded-md border border-[#353342] bg-[#15141b] px-2.5 py-1 text-[11px] text-[#c7c5d3]"
                >
                  <span>juniper</span>
                </div>
                <span
                  class="inline-flex items-center gap-1 rounded-md bg-[#a78bfa] px-2.5 py-1 text-[11px] font-semibold text-[#17161c]"
                >
                  <span>Save</span>
                  <Check class="h-3 w-3" />
                </span>
              </div>

              <div
                class="mt-2 flex items-center justify-between gap-2 border-t border-white/[0.05] pt-2"
              >
                <button
                  type="button"
                  :class="[
                    'inline-flex cursor-pointer items-center gap-1.5 rounded-md border px-2.5 py-1 text-[11px] font-medium transition',
                    isPinned
                      ? 'border-[#a78bfa]/60 bg-[#a78bfa]/20 text-[#e9d5ff]'
                      : 'border-[#353342] bg-[#262430] text-[#c7c5d3] hover:border-[#4b485c]',
                  ]"
                  @click="togglePin"
                >
                  <Pin class="h-3 w-3" />
                  <span>{{ isPinned ? 'Pinned over chat' : 'Pin card' }}</span>
                </button>
                <span class="text-[11px] text-[#9896a8]">Open in window</span>
              </div>
            </div>
          </div>

          <!-- Tabs Bar -->
          <div class="flex items-center gap-1.5 px-4 pt-3">
            <button
              v-for="tab in TABS"
              :key="tab.id"
              type="button"
              :class="[
                'cursor-pointer rounded-lg px-2.5 py-1.5 text-[11px] font-semibold transition-colors',
                activeTab === tab.id
                  ? 'bg-[#a78bfa] text-[#17161c]'
                  : 'border border-white/[0.07] bg-[#22202b] text-[#c7c5d3] hover:bg-[#2a2835]',
              ]"
              @click="selectTab(tab.id)"
            >
              {{ tab.label }}
            </button>
          </div>

          <!-- Fixed-Height Tab Content (zero layout jump) -->
          <div class="relative h-[168px] overflow-hidden p-3.5 pt-2.5">
            <Transition name="card-tab">
              <!-- PROFILE TAB -->
              <div
                v-if="activeTab === 'profile'"
                key="profile"
                class="flex h-full flex-col gap-2.5"
              >
                <div
                  class="flex items-center justify-between rounded-lg border border-white/[0.06] bg-[#211f2a]/60 px-3 py-2 text-[11px]"
                >
                  <span class="text-[#c7c5d3]">Live: Offline</span>
                  <span class="font-mono text-[10px] text-[#9896a8]">#pixelharbor</span>
                </div>

                <div class="grid flex-1 grid-cols-2 gap-2">
                  <div class="rounded-lg border border-white/[0.06] bg-[#211f2a]/60 p-2.5">
                    <div
                      class="flex items-center gap-1.5 text-[9px] font-semibold tracking-wider text-[#9896a8]"
                    >
                      <Calendar class="h-3 w-3" />
                      <span>ACCOUNT AGE</span>
                    </div>
                    <div class="mt-1 text-xs font-medium text-white">Created 6/1/2019</div>
                  </div>
                  <div class="rounded-lg border border-white/[0.06] bg-[#211f2a]/60 p-2.5">
                    <div
                      class="flex items-center gap-1.5 text-[9px] font-semibold tracking-wider text-[#9896a8]"
                    >
                      <Users class="h-3 w-3" />
                      <span>FOLLOW AGE</span>
                    </div>
                    <div class="mt-1 text-xs font-medium text-white">2 years 8 months</div>
                  </div>
                  <div class="rounded-lg border border-white/[0.06] bg-[#211f2a]/60 p-2.5">
                    <div
                      class="flex items-center gap-1.5 text-[9px] font-semibold tracking-wider text-[#9896a8]"
                    >
                      <Gift class="h-3 w-3" />
                      <span>SUBSCRIPTION</span>
                    </div>
                    <div class="mt-1 text-xs font-medium text-[#c4b5fd]">Tier 1 · 14 months</div>
                  </div>
                  <div class="rounded-lg border border-white/[0.06] bg-[#211f2a]/60 p-2.5">
                    <div
                      class="flex items-center gap-1.5 text-[9px] font-semibold tracking-wider text-[#9896a8]"
                    >
                      <Clock class="h-3 w-3" />
                      <span>CHANNEL ACTIVITY</span>
                    </div>
                    <div class="mt-1 text-xs font-medium text-white">1,428 messages</div>
                  </div>
                </div>
              </div>

              <!-- HISTORY TAB -->
              <div
                v-else-if="activeTab === 'history'"
                key="history"
                class="flex h-full flex-col gap-1.5"
              >
                <div class="flex items-center justify-between text-[10px] text-[#9896a8]">
                  <span>Recent messages in #pixelharbor</span>
                  <span class="font-mono">4 shown</span>
                </div>
                <div
                  class="flex flex-1 flex-col divide-y divide-white/[0.05] overflow-hidden rounded-lg border border-white/[0.06] bg-[#15141b]"
                >
                  <div
                    v-for="(item, idx) in HISTORY_MESSAGES"
                    :key="idx"
                    class="flex items-baseline gap-2 px-3 py-1.5 text-[11px]"
                  >
                    <span class="shrink-0 font-mono text-[10px] text-[#7b788b]">{{
                      item.time
                    }}</span>
                    <span class="truncate text-[#ecebf1]">{{ item.text }}</span>
                  </div>
                </div>
              </div>

              <!-- NOTES TAB -->
              <div v-else-if="activeTab === 'notes'" key="notes" class="flex h-full flex-col gap-2">
                <div class="flex items-center justify-between text-[11px]">
                  <span class="font-semibold text-white">Private moderator notes</span>
                  <span
                    class="rounded bg-[#34d399]/15 px-1.5 py-0.5 font-mono text-[10px] text-[#34d399]"
                  >
                    Saved locally
                  </span>
                </div>
                <div
                  class="flex-1 rounded-lg border border-[#a78bfa]/35 bg-[#15141b] p-3 text-xs leading-relaxed text-[#d7d5e2]"
                >
                  Regular community builder — shares custom color palettes for night builds and
                  helps new viewers with chat commands.
                  <span
                    class="ml-0.5 inline-block h-3.5 w-[1.5px] animate-pulse bg-[#a78bfa] align-middle"
                  />
                </div>
                <div class="text-[10px] text-[#8d8a9c]">
                  Visible only in your TwirChat workspace · Never sent to Twitch
                </div>
              </div>

              <!-- MODERATION TAB -->
              <div v-else key="moderation" class="flex h-full flex-col justify-between gap-2.5">
                <div class="rounded-lg border border-white/[0.06] bg-[#211f2a]/60 p-2.5">
                  <div class="text-[10px] font-semibold tracking-wider text-[#9896a8]">
                    QUICK TIMEOUT
                  </div>
                  <div class="mt-2 grid grid-cols-4 gap-1.5">
                    <button
                      v-for="dur in TIMEOUT_DURATIONS"
                      :key="dur"
                      type="button"
                      :class="[
                        'cursor-pointer rounded-md border py-1.5 font-mono text-xs font-semibold transition',
                        selectedTimeout === dur
                          ? 'border-[#fbbf24]/60 bg-[#fbbf24]/20 text-[#fde68a]'
                          : 'border-white/[0.08] bg-[#15141b] text-[#c7c5d3] hover:border-white/20',
                      ]"
                      @click="selectedTimeout = dur"
                    >
                      {{ dur }}
                    </button>
                  </div>
                </div>

                <div class="grid grid-cols-3 gap-2">
                  <div
                    class="flex items-center justify-center gap-1.5 rounded-lg border border-white/[0.08] bg-[#24222e] py-2 text-[11px] font-semibold text-[#ecebf1]"
                  >
                    <Trash2 class="h-3.5 w-3.5 text-[#9896a8]" />
                    <span>Clear msgs</span>
                  </div>
                  <div
                    class="flex items-center justify-center gap-1.5 rounded-lg border border-[#a78bfa]/35 bg-[#a78bfa]/15 py-2 text-[11px] font-semibold text-[#d8b4fe]"
                  >
                    <Shield class="h-3.5 w-3.5" />
                    <span>VIP / Mod</span>
                  </div>
                  <div
                    class="flex items-center justify-center gap-1.5 rounded-lg border border-[#f87171]/40 bg-[#f87171]/15 py-2 text-[11px] font-semibold text-[#fca5a5]"
                  >
                    <Ban class="h-3.5 w-3.5" />
                    <span>Ban user</span>
                  </div>
                </div>
              </div>
            </Transition>
          </div>
        </div>
      </div>
    </div>

    <!-- Dimmed Bottom Composer -->
    <div class="shrink-0 border-t border-[#2f2d39] bg-[#191820] p-2 opacity-50">
      <div
        class="flex items-center gap-2 rounded-lg border border-[#2f2d39] bg-[#121116] px-2.5 py-1.5 text-xs text-[#7b788b]"
      >
        <span>Message PixelHarbor as @pixelharbor...</span>
        <Smile class="ml-auto h-3.5 w-3.5 text-[#7b788b]" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.card-tab-enter-active,
.card-tab-leave-active {
  transition:
    opacity 0.18s ease,
    transform 0.18s ease;
}

.card-tab-leave-active {
  position: absolute;
  inset: 0.625rem 0.875rem 0.875rem;
}

.card-tab-enter-from {
  opacity: 0;
  transform: translateY(4px);
}

.card-tab-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}
</style>
