<script setup lang="ts">
import {
  AlertTriangle,
  Check,
  Clock,
  Copy,
  ExternalLink,
  EyeOff,
  Globe,
  Home,
  Lock,
  MessageSquare,
  PenLine,
  Plus,
  RefreshCw,
  Search,
  Send,
  Settings,
  SlidersHorizontal,
  Smile,
  Users,
} from 'lucide-vue-next'
import { nextTick, onUnmounted, ref, watch, type ComponentPublicInstance } from 'vue'

import { usePreviewVisibility } from '@/composables/app/usePreviewVisibility'

import { BG_MESSAGES, HISTORY_MESSAGES, TABS } from './consts'
import { UserCardTab } from './types'

type CursorTarget =
  | 'tab-profile'
  | 'tab-moderation'
  | 'tab-notes'
  | 'tab-history'
  | 'btn-copy-id'
  | 'btn-follow'
  | 'btn-save-alias'
  | 'btn-refresh'

const activeTab = ref<UserCardTab>(UserCardTab.Profile)
const userInteracted = ref(false)
const copiedId = ref(false)
const isFollowing = ref(false)
const aliasSaved = ref(false)
const isRefreshing = ref(false)

const rootRef = ref<HTMLElement | null>(null)
const isVisible = usePreviewVisibility(rootRef)

const cursorVisible = ref(false)
const cursorX = ref(240)
const cursorY = ref(180)
const cursorClicking = ref(false)
const rippleActive = ref(false)

const targetRefs = new Map<CursorTarget, HTMLElement>()
let runGeneration = 0
let disposed = false

function setTargetRef(key: CursorTarget, el: Element | ComponentPublicInstance | null): void {
  if (el instanceof HTMLElement) targetRefs.set(key, el)
  else targetRefs.delete(key)
}

function selectTab(tab: UserCardTab): void {
  activeTab.value = tab
  userInteracted.value = true
}

function isRunning(gen: number): boolean {
  return !disposed && !userInteracted.value && gen === runGeneration
}

function waitMs(ms: number, gen: number): Promise<boolean> {
  return new Promise((resolve) => {
    setTimeout(() => resolve(isRunning(gen)), ms)
  })
}

function moveCursorTo(key: CursorTarget): boolean {
  const root = rootRef.value
  const el = targetRefs.get(key)
  if (!root || !el) return false
  const rootRect = root.getBoundingClientRect()
  const rect = el.getBoundingClientRect()
  cursorX.value = rect.left - rootRect.left + rect.width * 0.55
  cursorY.value = rect.top - rootRect.top + rect.height * 0.55
  return true
}

async function clickTarget(key: CursorTarget, action: () => void, gen: number): Promise<boolean> {
  await nextTick()
  if (!moveCursorTo(key)) return waitMs(400, gen)
  if (!(await waitMs(560, gen))) return false
  cursorClicking.value = true
  rippleActive.value = true
  action()
  if (!(await waitMs(220, gen))) return false
  cursorClicking.value = false
  if (!(await waitMs(240, gen))) return false
  rippleActive.value = false
  return waitMs(700, gen)
}

function triggerCopy(): void {
  copiedId.value = true
  setTimeout(() => {
    copiedId.value = false
  }, 1100)
}

function triggerAliasSave(): void {
  aliasSaved.value = true
  setTimeout(() => {
    aliasSaved.value = false
  }, 1100)
}

function triggerRefresh(): void {
  isRefreshing.value = true
  setTimeout(() => {
    isRefreshing.value = false
  }, 750)
}

async function runDemoCycle(gen: number): Promise<boolean> {
  if (!(await clickTarget('tab-moderation', () => (activeTab.value = UserCardTab.Moderation), gen)))
    return false
  if (!(await clickTarget('btn-copy-id', triggerCopy, gen))) return false
  if (!(await clickTarget('btn-follow', () => (isFollowing.value = !isFollowing.value), gen)))
    return false
  if (!(await clickTarget('tab-notes', () => (activeTab.value = UserCardTab.Notes), gen)))
    return false
  if (!(await clickTarget('btn-save-alias', triggerAliasSave, gen))) return false
  if (!(await clickTarget('tab-history', () => (activeTab.value = UserCardTab.History), gen)))
    return false
  if (!(await clickTarget('btn-refresh', triggerRefresh, gen))) return false
  return clickTarget('tab-profile', () => (activeTab.value = UserCardTab.Profile), gen)
}

async function runDemoLoop(gen: number): Promise<void> {
  if (!(await waitMs(650, gen))) return
  cursorVisible.value = true
  while (isRunning(gen)) {
    if (!(await runDemoCycle(gen))) return
  }
}

function stopLoop(): void {
  runGeneration += 1
  cursorVisible.value = false
  cursorClicking.value = false
  rippleActive.value = false
}

watch(isVisible, (active) => {
  if (active && !userInteracted.value) {
    runGeneration += 1
    runDemoLoop(runGeneration).catch(() => undefined)
  } else {
    stopLoop()
  }
})

watch(userInteracted, (interacted) => {
  if (interacted) stopLoop()
})

onUnmounted(() => {
  disposed = true
  stopLoop()
})
</script>

<template>
  <div
    ref="rootRef"
    class="relative flex h-full min-h-[520px] flex-col overflow-hidden rounded-2xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_30px_90px_-24px_rgba(0,0,0,0.95),0_10px_40px_-16px_rgba(93,88,245,0.2)] select-none [overflow-anchor:none]"
  >
    <!-- Top Bar (1-to-1 GPUIX WindowTitleBar) -->
    <div
      class="flex h-10 shrink-0 items-center justify-between border-b border-[#2f2d39] bg-[#121116] px-2 opacity-60"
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
              3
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
          <span>My channels</span>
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

    <!-- Backdrop Chat + UserCard Modal -->
    <div class="relative flex-1 overflow-hidden bg-[#121116]">
      <div class="pointer-events-none flex flex-col opacity-25">
        <div
          v-for="(msg, idx) in BG_MESSAGES"
          :key="idx"
          class="flex items-start gap-2.5 border-t border-white/4 px-3 py-2.5 first:border-t-0"
        >
          <ChatUserAvatar
            :name="msg.author"
            size-class="h-6 w-6"
            :fallback-bg="msg.bg"
            :fallback-text="msg.fg"
          />
          <div class="min-w-0">
            <div class="text-[11px] font-semibold" :style="{ color: msg.color }">
              {{ msg.author }}
            </div>
            <div class="truncate text-[11px] text-[#c7c5d3]">{{ msg.text }}</div>
          </div>
        </div>
      </div>

      <div class="absolute inset-0 flex items-center justify-center bg-black/50 p-3">
        <div
          class="flex w-full max-w-[540px] flex-col overflow-hidden rounded-2xl border border-[#34323f] bg-[#211f28] shadow-[0_24px_60px_-16px_rgba(0,0,0,0.95)]"
        >
          <!-- Banner Header (1-to-1 GPUIX UserCardDialog) -->
          <div
            class="relative m-3 mb-2.5 flex items-start justify-between gap-3 overflow-hidden rounded-xl border border-white/12 px-4 py-3.5"
            style="
              background: linear-gradient(
                135deg,
                rgba(109, 69, 194, 0.72) 0%,
                rgba(72, 41, 134, 0.58) 55%,
                rgba(43, 30, 74, 0.78) 100%
              );
            "
          >
            <span
              class="pointer-events-none absolute -top-6 -left-4 h-36 w-36 rounded-full bg-white/[0.06]"
            />
            <span
              class="pointer-events-none absolute -top-10 right-16 h-44 w-44 rounded-full bg-white/[0.06]"
            />

            <div class="relative z-10 flex items-center gap-3.5">
              <ChatUserAvatar
                name="infybtw"
                size-class="h-14 w-14 border-2 border-white/50 shadow-md"
              />
              <div class="flex flex-col items-start gap-1">
                <div
                  class="inline-flex items-center gap-1.5 rounded-lg bg-black/45 px-2.5 py-0.5 backdrop-blur-xs"
                >
                  <span class="text-sm font-bold text-white">Infybtw</span>
                  <ChatRoleBadge role="mod" />
                  <ChatRoleBadge role="vip" />
                </div>
                <span
                  class="inline-flex rounded-full bg-black/45 px-2.5 py-0.5 text-[11px] font-medium text-[#d6d4e0]"
                >
                  @infybtw
                </span>
                <span
                  class="inline-flex items-center gap-1 rounded-full bg-[#9146ff] px-2 py-0.5 text-[9px] font-bold tracking-wider text-white"
                >
                  <svg class="h-2.5 w-2.5" viewBox="0 0 24 24" fill="currentColor">
                    <path
                      d="M4.3 3 3 6.3v13.4h4.5V22l2.3-2.3h3.6l6.6-6.6V3H4.3zm14.1 9.4-2.7 2.7h-4.5l-2.3 2.3v-2.3H6.2V4.8h12.2v7.6z"
                    />
                  </svg>
                  <span>TWITCH</span>
                </span>
              </div>
            </div>

            <span
              class="relative z-10 inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-white/10 bg-black/75 px-3 py-1.5 text-[11px] font-medium text-white"
            >
              <ExternalLink class="h-3 w-3" />
              <span>Open channel</span>
            </span>
          </div>

          <!-- 4-Tab Bar -->
          <div class="px-3">
            <div class="flex items-center gap-1 rounded-xl border border-white/8 bg-[#15141b] p-1">
              <button
                v-for="tab in TABS"
                :key="tab.id"
                :ref="(el) => setTargetRef(`tab-${tab.id}`, el)"
                type="button"
                :class="[
                  'flex flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-lg px-2 py-1.5 text-[11px] whitespace-nowrap transition-all',
                  activeTab === tab.id
                    ? 'bg-[#a78bfa] font-semibold text-[#141319] shadow-sm'
                    : 'font-medium text-[#9896a8] hover:bg-white/5 hover:text-[#ecebf1]',
                ]"
                @click="selectTab(tab.id)"
              >
                <Users v-if="tab.id === UserCardTab.Profile" class="h-3.5 w-3.5 shrink-0" />
                <SlidersHorizontal
                  v-else-if="tab.id === UserCardTab.Moderation"
                  class="h-3.5 w-3.5 shrink-0"
                />
                <PenLine v-else-if="tab.id === UserCardTab.Notes" class="h-3.5 w-3.5 shrink-0" />
                <Clock v-else class="h-3.5 w-3.5 shrink-0" />
                <span class="truncate">{{ tab.label }}</span>
              </button>
            </div>
          </div>

          <!-- Fixed-Height Tab Body -->
          <div class="relative h-[244px] overflow-hidden p-3">
            <Transition name="card-tab">
              <!-- TAB 1: Profile -->
              <div
                v-if="activeTab === UserCardTab.Profile"
                key="profile"
                class="flex h-full flex-col justify-center rounded-xl border border-white/8 bg-[#1f1e27]/85 p-4 text-center"
              >
                <ChatUserAvatar
                  name="infybtw"
                  size-class="mx-auto h-16 w-16 border border-white/12 shadow-inner"
                  rounded-class="rounded-xl"
                />
                <div class="mt-2.5 text-sm font-semibold text-white">infybtw</div>
                <div class="text-xs text-[#9896a8]">@infybtw</div>
                <div
                  class="mt-3.5 flex w-full items-center justify-center gap-1.5 rounded-lg border border-white/10 bg-white/[0.03] py-2 text-[11px] font-medium text-[#d6d4e0]"
                >
                  <ExternalLink class="h-3 w-3 text-[#9896a8]" />
                  <span>Open full size</span>
                </div>
              </div>

              <!-- TAB 2: Actions & moderation -->
              <div
                v-else-if="activeTab === UserCardTab.Moderation"
                key="moderation"
                class="flex h-full flex-col gap-2.5"
              >
                <div class="grid grid-cols-2 gap-2.5">
                  <div class="rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                    <div class="flex items-center gap-2">
                      <span
                        class="flex h-6 w-6 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]"
                      >
                        <Users class="h-3.5 w-3.5" />
                      </span>
                      <span class="text-xs font-semibold text-white">Active</span>
                    </div>
                    <div class="mt-2.5 grid grid-cols-2 gap-1.5">
                      <button
                        :ref="(el) => setTargetRef('btn-copy-id', el)"
                        type="button"
                        :class="[
                          'inline-flex cursor-pointer items-center gap-1 rounded-md border px-2 py-1 text-[10px] transition',
                          copiedId
                            ? 'border-[#34d399]/50 bg-[#34d399]/15 text-[#86efac]'
                            : 'border-white/8 bg-white/[0.03] text-[#d6d4e0]',
                        ]"
                        @click="triggerCopy"
                      >
                        <Check v-if="copiedId" class="h-2.5 w-2.5 shrink-0" />
                        <Copy v-else class="h-2.5 w-2.5 shrink-0 text-[#9896a8]" />
                        <span class="truncate">{{ copiedId ? 'Copied!' : 'Copy user ID' }}</span>
                      </button>
                      <span
                        class="inline-flex items-center gap-1 rounded-md border border-white/8 bg-white/[0.03] px-2 py-1 text-[10px] text-[#d6d4e0]"
                      >
                        <Copy class="h-2.5 w-2.5 shrink-0 text-[#9896a8]" />
                        <span class="truncate">Copy name</span>
                      </span>
                    </div>
                    <div
                      class="mt-1.5 flex items-center gap-1.5 rounded-md border border-white/8 bg-white/[0.03] px-2 py-1 text-[10px] text-[#d6d4e0]"
                    >
                      <EyeOff class="h-2.5 w-2.5 shrink-0 text-[#9896a8]" />
                      <span>Ignore highlights</span>
                    </div>
                  </div>

                  <div class="rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                    <div class="flex items-center gap-2">
                      <span
                        class="flex h-6 w-6 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]"
                      >
                        <Users class="h-3.5 w-3.5" />
                      </span>
                      <span class="text-xs font-semibold text-white">Users actions</span>
                    </div>
                    <div class="mt-2.5 grid grid-cols-2 gap-1.5">
                      <span
                        class="inline-flex items-center gap-1 rounded-md border border-white/8 bg-white/[0.03] px-2 py-1 text-[10px] text-[#d6d4e0]"
                      >
                        <Lock class="h-2.5 w-2.5 shrink-0 text-[#9896a8]" />
                        <span>Block</span>
                      </span>
                      <button
                        :ref="(el) => setTargetRef('btn-follow', el)"
                        type="button"
                        :class="[
                          'inline-flex cursor-pointer items-center gap-1 rounded-md border px-2 py-1 text-[10px] transition',
                          isFollowing
                            ? 'border-[#a78bfa]/60 bg-[#a78bfa]/18 text-[#e9d5ff]'
                            : 'border-white/8 bg-white/[0.03] text-[#d6d4e0]',
                        ]"
                        @click="isFollowing = !isFollowing"
                      >
                        <Check v-if="isFollowing" class="h-2.5 w-2.5 shrink-0" />
                        <Plus v-else class="h-2.5 w-2.5 shrink-0 text-[#9896a8]" />
                        <span>{{ isFollowing ? 'Following' : 'Follow' }}</span>
                      </button>
                    </div>
                  </div>
                </div>

                <div class="flex-1 rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                  <div class="flex items-center gap-2">
                    <span
                      class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]"
                    >
                      <AlertTriangle class="h-3.5 w-3.5" />
                    </span>
                    <div class="min-w-0">
                      <div class="text-xs font-semibold text-white">Warning</div>
                      <div class="truncate text-[10px] text-[#9896a8]">
                        Send a formal warning with the selected reason.
                      </div>
                    </div>
                  </div>
                  <div class="mt-2 text-[10px] text-[#9896a8]">Reason</div>
                  <div
                    class="mt-1 rounded-md border border-white/8 bg-[#141319] px-2.5 py-1 text-[10px] text-[#7b788b]"
                  >
                    Select or enter warning reason...
                  </div>
                </div>
              </div>

              <!-- TAB 3: Notes -->
              <div
                v-else-if="activeTab === UserCardTab.Notes"
                key="notes"
                class="flex h-full flex-col gap-2.5"
              >
                <div class="rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                  <div class="flex items-center gap-2">
                    <span
                      class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]"
                    >
                      <PenLine class="h-3.5 w-3.5" />
                    </span>
                    <div class="min-w-0">
                      <div class="text-xs font-semibold text-white">Display alias</div>
                      <div class="truncate text-[10px] text-[#9896a8]">
                        Replaces the displayed name in chat. Leave empty to remove alias.
                      </div>
                    </div>
                  </div>
                  <div class="mt-2.5 flex items-center gap-2">
                    <div
                      class="flex-1 rounded-lg border border-white/10 bg-[#141319] px-2.5 py-1.5 text-[11px] text-[#ecebf1]"
                    >
                      infybtw
                    </div>
                    <button
                      :ref="(el) => setTargetRef('btn-save-alias', el)"
                      type="button"
                      :class="[
                        'inline-flex cursor-pointer items-center gap-1 rounded-lg px-3 py-1.5 text-[11px] font-semibold transition',
                        aliasSaved ? 'bg-[#34d399] text-[#052e16]' : 'bg-[#a78bfa] text-[#141319]',
                      ]"
                      @click="triggerAliasSave"
                    >
                      <Check class="h-3 w-3" />
                      <span>{{ aliasSaved ? 'Saved' : 'Save' }}</span>
                    </button>
                  </div>
                </div>

                <div class="flex-1 rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                  <div class="flex items-center gap-2">
                    <span
                      class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]"
                    >
                      <PenLine class="h-3.5 w-3.5" />
                    </span>
                    <div class="min-w-0">
                      <div class="text-xs font-semibold text-white">Make note</div>
                      <div class="truncate text-[10px] text-[#9896a8]">
                        Private notes saved on this device. Supports Markdown headings, lists and
                        quotes.
                      </div>
                    </div>
                  </div>
                  <div
                    class="mt-2 rounded-lg border border-white/8 bg-[#141319] px-2.5 py-1.5 text-[11px] text-[#c7c5d3]"
                  >
                    Regular community builder — shares custom color palettes for night builds.
                  </div>
                </div>
              </div>

              <!-- TAB 4: History -->
              <div
                v-else
                key="history"
                class="flex h-full flex-col gap-2 rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3"
              >
                <div class="flex items-center gap-2">
                  <span
                    class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]"
                  >
                    <Clock class="h-3.5 w-3.5" />
                  </span>
                  <div class="min-w-0">
                    <div class="text-xs font-semibold text-white">Chat logs</div>
                    <div class="truncate text-[10px] text-[#9896a8]">
                      Messages from this user in Satont
                    </div>
                  </div>
                </div>

                <button
                  :ref="(el) => setTargetRef('btn-refresh', el)"
                  type="button"
                  class="flex cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-white/10 bg-white/[0.03] py-1.5 text-[11px] font-medium text-[#d6d4e0] transition hover:border-white/20"
                  @click="triggerRefresh"
                >
                  <RefreshCw
                    :class="[
                      'h-3 w-3 text-[#9896a8]',
                      isRefreshing ? 'animate-spin text-[#c4b5fd]' : '',
                    ]"
                  />
                  <span>{{ isRefreshing ? 'Refreshing...' : 'Refresh' }}</span>
                </button>

                <div
                  class="flex flex-1 flex-col divide-y divide-white/5 overflow-hidden rounded-lg border border-white/8 bg-[#141319]"
                >
                  <div
                    v-for="(item, idx) in HISTORY_MESSAGES"
                    :key="idx"
                    class="flex items-baseline gap-2 px-2.5 py-1.5 text-[11px]"
                  >
                    <span class="shrink-0 font-mono text-[10px] text-[#7b788b]">{{
                      item.time
                    }}</span>
                    <span class="truncate text-[#ecebf1]">{{ item.text }}</span>
                  </div>
                </div>
              </div>
            </Transition>
          </div>
        </div>
      </div>
    </div>

    <!-- Flat Full-Bleed Composer -->
    <div
      class="flex min-h-[38px] shrink-0 items-center gap-1.5 border-t border-[#2f2d39] bg-[#17161c] px-1.5 py-1 text-[13px] text-[#9896a8]/60 opacity-50"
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

    <!-- Animated Virtual Cursor -->
    <div
      v-if="cursorVisible"
      class="pointer-events-none absolute top-0 left-0 z-30 transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)]"
      :style="{ transform: `translate3d(${cursorX}px, ${cursorY}px, 0)` }"
    >
      <span
        v-if="rippleActive"
        class="absolute -top-2.5 -left-2.5 h-6 w-6 animate-ping rounded-full bg-[#a78bfa]/45"
      />
      <svg
        class="h-5 w-5 drop-shadow-[0_2px_6px_rgba(0,0,0,0.85)] transition-transform duration-150"
        :class="cursorClicking ? 'scale-90' : 'scale-100'"
        viewBox="0 0 24 24"
        fill="none"
      >
        <path
          d="M5 3L19 12.5L12.5 13.8L9.2 20.5L5 3Z"
          fill="#ffffff"
          stroke="#141319"
          stroke-width="1.6"
          stroke-linejoin="round"
        />
      </svg>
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
  inset: 0.75rem;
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
