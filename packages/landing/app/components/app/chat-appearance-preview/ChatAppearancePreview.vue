<script setup lang="ts">
import {
  Bell,
  Check,
  ChevronDown,
  Clock,
  Globe,
  GripHorizontal,
  MessageSquare,
  MoreVertical,
  Pause,
  Reply,
  Search,
  Settings,
  SlidersHorizontal,
  Type,
  Users,
  X,
} from 'lucide-vue-next'
import { computed, onUnmounted, ref, watch, type ComponentPublicInstance } from 'vue'

import { usePreviewVisibility } from '@/composables/app/usePreviewVisibility'

import { DEMO_SEQUENCE, DISPLAY_TOGGLES, HEADER_ACTION_CHIPS, SAMPLE_MESSAGES } from './consts'
import type { AppearanceLayoutMode, DemoTargetKey, DisplayToggleId, HeaderActionId } from './types'

const rootRef = ref<HTMLElement | null>(null)
const sliderTrackRef = ref<HTMLElement | null>(null)
const isVisible = usePreviewVisibility(rootRef)

const fontSize = ref(13)
const layoutMode = ref<AppearanceLayoutMode>('modern')
const pinnedActions = ref<HeaderActionId[]>([])
const toggles = ref<Record<DisplayToggleId, boolean>>({
  colorStripe: true,
  avatars: true,
  badges: true,
  timestamp: true,
  borders: true,
})

const userInteracted = ref(false)
const cursorVisible = ref(false)
const cursorX = ref(240)
const cursorY = ref(200)
const cursorClicking = ref(false)
const cursorDragging = ref(false)
const rippleActive = ref(false)

const targetRefs = new Map<DemoTargetKey, HTMLElement>()
let runGeneration = 0
let disposed = false

const pinnedSet = computed(() => new Set(pinnedActions.value))
const sliderPercent = computed(() => ((fontSize.value - 11) / (22 - 11)) * 100)

function setTargetRef(key: DemoTargetKey, el: Element | ComponentPublicInstance | null): void {
  if (el instanceof HTMLElement) targetRefs.set(key, el)
  else targetRefs.delete(key)
}

function togglePin(id: HeaderActionId, manual = false): void {
  if (manual) userInteracted.value = true
  pinnedActions.value = pinnedActions.value.includes(id)
    ? pinnedActions.value.filter((item) => item !== id)
    : [...pinnedActions.value, id]
}

function toggleDisplay(id: DisplayToggleId, manual = false): void {
  if (manual) userInteracted.value = true
  toggles.value[id] = !toggles.value[id]
}

function setLayout(mode: AppearanceLayoutMode, manual = false): void {
  if (manual) userInteracted.value = true
  layoutMode.value = mode
}

function setFont(size: number, manual = false): void {
  if (manual) userInteracted.value = true
  fontSize.value = size
}

function onFontInput(event: Event): void {
  if (event.target instanceof HTMLInputElement) setFont(Number(event.target.value), true)
}

function applyClickStep(step: DemoTargetKey): void {
  if (step === 'btn-filters') togglePin('filters')
  else if (step === 'btn-search') togglePin('search')
  else if (step === 'layout-compact') setLayout('compact')
  else if (step === 'layout-modern') setLayout('modern')
  else if (step === 'toggle-colorStripe') toggleDisplay('colorStripe')
  else if (step === 'toggle-avatars') toggleDisplay('avatars')
  else if (step === 'toggle-timestamp') toggleDisplay('timestamp')
  else if (step === 'toggle-borders') toggleDisplay('borders')
}

function isRunning(gen: number): boolean {
  return !disposed && !userInteracted.value && gen === runGeneration
}

function waitMs(ms: number, gen: number): Promise<boolean> {
  return new Promise((resolve) => {
    setTimeout(() => resolve(isRunning(gen)), ms)
  })
}

function moveCursorTo(key: DemoTargetKey): boolean {
  const root = rootRef.value
  const el = targetRefs.get(key)
  if (!root || !el) return false
  const rootRect = root.getBoundingClientRect()
  const rect = el.getBoundingClientRect()
  cursorX.value = rect.left - rootRect.left + rect.width * 0.5
  cursorY.value = rect.top - rootRect.top + rect.height * 0.5
  return true
}

function positionCursorOnSlider(size: number): boolean {
  const root = rootRef.value
  const track = sliderTrackRef.value
  if (!root || !track) return false
  const rootRect = root.getBoundingClientRect()
  const trackRect = track.getBoundingClientRect()
  const pct = (size - 11) / (22 - 11)
  cursorX.value = trackRect.left - rootRect.left + trackRect.width * pct
  cursorY.value = trackRect.top - rootRect.top + trackRect.height * 0.5
  return true
}

async function dragSliderTo(targetSize: number, gen: number): Promise<boolean> {
  if (!positionCursorOnSlider(fontSize.value)) return waitMs(400, gen)
  if (!(await waitMs(560, gen))) return false
  cursorClicking.value = true
  cursorDragging.value = true
  const startSize = fontSize.value
  const steps = 16
  for (let i = 1; i <= steps; i += 1) {
    const t = i / steps
    const nextSize = startSize + (targetSize - startSize) * t
    fontSize.value = Math.round(nextSize * 10) / 10
    positionCursorOnSlider(nextSize)
    if (!(await waitMs(28, gen))) return false
  }
  fontSize.value = targetSize
  positionCursorOnSlider(targetSize)
  cursorDragging.value = false
  cursorClicking.value = false
  return waitMs(750, gen)
}

async function runStep(step: DemoTargetKey, gen: number): Promise<boolean> {
  if (step === 'font-16') return dragSliderTo(16, gen)
  if (step === 'font-14') return dragSliderTo(13, gen)
  if (!moveCursorTo(step)) return waitMs(500, gen)
  if (!(await waitMs(560, gen))) return false
  cursorClicking.value = true
  rippleActive.value = true
  applyClickStep(step)
  if (!(await waitMs(220, gen))) return false
  cursorClicking.value = false
  if (!(await waitMs(240, gen))) return false
  rippleActive.value = false
  return waitMs(750, gen)
}

async function runDemoLoop(gen: number): Promise<void> {
  if (!(await waitMs(700, gen))) return
  cursorVisible.value = true
  let idx = 0
  while (isRunning(gen)) {
    const step = DEMO_SEQUENCE[idx]
    idx = (idx + 1) % DEMO_SEQUENCE.length
    if (step && !(await runStep(step, gen))) return
  }
}

function stopLoop(): void {
  runGeneration += 1
  cursorVisible.value = false
  cursorClicking.value = false
  cursorDragging.value = false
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
    class="relative flex h-full flex-col overflow-hidden rounded-2xl border border-[#34323f] bg-[#211f28] text-[#ecebf1] shadow-[0_30px_90px_-24px_rgba(0,0,0,0.95),0_10px_40px_-16px_rgba(93,88,245,0.2)] select-none [overflow-anchor:none]"
  >
    <!-- Dialog Header (1-to-1 GPUIX ChatAppearanceDialog) -->
    <div
      class="flex shrink-0 items-center justify-between border-b border-[#2f2d39] bg-[#211f28] px-5 py-3.5"
    >
      <div>
        <div class="text-[16px] font-bold text-[#ecebf1]">Chat appearance</div>
        <div class="text-[11px] text-[#9896a8]">Preview updates as you change the options.</div>
      </div>
      <span class="inline-flex h-6 w-6 items-center justify-center rounded-md text-[#9896a8]">
        <X class="h-3.5 w-3.5" />
      </span>
    </div>

    <!-- Live Mini Preview Strip (Fixed height — zero layout jump) -->
    <div
      class="mx-3.5 mt-3 shrink-0 overflow-hidden rounded-xl border border-[#2f2d39] bg-[#17161c]"
    >
      <div
        class="flex min-h-[30px] items-center justify-between border-b border-[#2f2d39] bg-[#17161c] px-2.5 py-1 text-[11px]"
      >
        <div class="flex items-center gap-1.5">
          <span class="h-[7px] w-[7px] rounded-full bg-[#22c55e]" />
          <span class="text-[#9896a8]/60">·</span>
          <span class="font-semibold text-[#22c55e]">1.3K</span>
          <span class="text-[#9896a8]/60">·</span>
          <span class="text-[#9896a8]">Satont</span>
        </div>
        <div class="flex items-center gap-1.5 text-[#9896a8]">
          <Clock v-if="pinnedSet.has('history')" class="h-3.5 w-3.5 text-[#c4b5fd]" />
          <Globe v-if="pinnedSet.has('activities')" class="h-3.5 w-3.5 text-[#c4b5fd]" />
          <Reply v-if="pinnedSet.has('whispers')" class="h-3.5 w-3.5 text-[#c4b5fd]" />
          <SlidersHorizontal v-if="pinnedSet.has('filters')" class="h-3.5 w-3.5 text-[#c4b5fd]" />
          <Search v-if="pinnedSet.has('search')" class="h-3.5 w-3.5 text-[#c4b5fd]" />
          <Users v-if="pinnedSet.has('chatters')" class="h-3.5 w-3.5 text-[#c4b5fd]" />
          <Pause class="h-3.5 w-3.5" />
          <Bell class="h-3.5 w-3.5" />
          <MoreVertical class="h-3.5 w-3.5" />
        </div>
      </div>

      <div class="flex h-[112px] flex-col justify-center overflow-hidden">
        <div
          v-for="msg in SAMPLE_MESSAGES"
          :key="msg.id"
          :class="[
            'transition-colors duration-200',
            toggles.borders ? 'border-t border-white/[0.06] first:border-t-0' : '',
            layoutMode === 'compact'
              ? 'flex items-center gap-1.5 px-2.5 py-1.5'
              : 'flex items-start gap-2 px-2.5 py-2',
          ]"
          :style="
            toggles.colorStripe
              ? { borderLeft: `2px solid ${msg.stripeColor}` }
              : { borderLeft: '2px solid transparent' }
          "
        >
          <template v-if="layoutMode === 'compact'">
            <span v-if="toggles.timestamp" class="shrink-0 font-mono text-[10px] text-[#7b788b]">
              {{ msg.time }}
            </span>
            <ChatUserAvatar
              v-if="toggles.avatars"
              :name="msg.author"
              size-class="h-[18px] w-[18px]"
            />
            <ChatRoleBadge v-if="toggles.badges" :role="msg.role" />
            <span
              class="shrink-0 font-semibold"
              :style="{ color: msg.authorColor, fontSize: `${Math.round(fontSize)}px` }"
            >
              {{ msg.author }}:
            </span>
            <span
              class="truncate text-[#ecebf1]"
              :style="{ fontSize: `${Math.round(fontSize)}px` }"
            >
              {{ msg.text }}
            </span>
          </template>

          <template v-else>
            <ChatUserAvatar v-if="toggles.avatars" :name="msg.author" size-class="mt-0.5 h-7 w-7" />
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-1.5">
                <ChatRoleBadge v-if="toggles.badges" :role="msg.role" />
                <span
                  class="font-semibold"
                  :style="{ color: msg.authorColor, fontSize: `${Math.round(fontSize)}px` }"
                >
                  {{ msg.author }}
                </span>
                <span v-if="toggles.timestamp" class="font-mono text-[10px] text-[#7b788b]">
                  {{ msg.time }}
                </span>
              </div>
              <p
                class="truncate leading-snug text-[#ecebf1]"
                :style="{ fontSize: `${Math.round(fontSize)}px` }"
              >
                {{ msg.text }}
              </p>
            </div>
          </template>
        </div>
      </div>
    </div>

    <!-- Two-Column Settings Grid (1-to-1 GPUIX ChatAppearanceDialog) -->
    <div class="grid flex-1 grid-cols-1 gap-3 p-3.5 sm:grid-cols-2">
      <!-- Left Card: Font Size + Display Switches -->
      <div
        class="flex flex-col justify-between rounded-xl border border-white/8 bg-[#1f1e27]/80 p-3.5"
      >
        <div>
          <div class="flex items-center justify-between text-[10px] font-semibold text-[#9896a8]">
            <span class="inline-flex items-center gap-1.5 tracking-wider uppercase">
              <SlidersHorizontal class="h-3 w-3" />
              <span>Font size</span>
            </span>
            <span class="font-mono text-white">{{ Math.round(fontSize) }}px</span>
          </div>

          <div class="relative mt-2.5 flex h-4 items-center">
            <div ref="sliderTrackRef" class="relative h-1.5 w-full rounded-full bg-white/10">
              <span
                class="block h-full rounded-full bg-[#a78bfa]"
                :style="{ width: `${sliderPercent}%` }"
              />
              <span
                class="pointer-events-none absolute top-1/2 h-3.5 w-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-[#a78bfa] shadow"
                :style="{ left: `${sliderPercent}%` }"
              />
            </div>
            <input
              type="range"
              min="11"
              max="22"
              step="1"
              :value="Math.round(fontSize)"
              aria-label="Chat font size"
              class="absolute inset-0 h-full w-full cursor-pointer opacity-0"
              @input="onFontInput"
            />
          </div>
          <div class="mt-1 flex justify-between text-[9px] text-[#7b788b]">
            <span>11</span>
            <span>22</span>
          </div>
        </div>

        <div class="mt-3">
          <div
            class="mb-2 flex items-center gap-1.5 text-[10px] font-semibold tracking-wider text-[#9896a8] uppercase"
          >
            <Settings class="h-3 w-3" />
            <span>Display</span>
          </div>

          <div class="flex flex-col gap-2">
            <button
              v-for="item in DISPLAY_TOGGLES"
              :key="item.id"
              type="button"
              class="flex w-full cursor-pointer items-center justify-between text-left text-[11.5px] text-[#e4e2ec] transition hover:text-white"
              @click="toggleDisplay(item.id, true)"
            >
              <span>{{ item.label }}</span>
              <span
                :ref="(el) => setTargetRef(`toggle-${item.id}`, el)"
                :class="[
                  'inline-flex h-4 w-7 shrink-0 items-center rounded-full p-0.5 transition-colors',
                  toggles[item.id] ? 'bg-[#a78bfa]' : 'bg-white/15',
                ]"
              >
                <span
                  :class="[
                    'h-3 w-3 rounded-full bg-[#141319] transition-transform',
                    toggles[item.id] ? 'translate-x-3' : 'translate-x-0',
                  ]"
                />
              </span>
            </button>
          </div>
        </div>
      </div>

      <!-- Right Card: Chat Font + Header Buttons + Layout -->
      <div
        class="flex flex-col justify-between gap-3 rounded-xl border border-white/8 bg-[#1f1e27]/80 p-3.5"
      >
        <div>
          <div
            class="flex items-center gap-1.5 text-[10px] font-semibold tracking-wider text-[#9896a8] uppercase"
          >
            <Type class="h-3 w-3" />
            <span>Chat font</span>
          </div>
          <div
            class="mt-1.5 flex items-center justify-between rounded-lg border border-white/10 bg-[#141319] px-2.5 py-1.5 text-[11px]"
          >
            <div class="flex items-center gap-1.5">
              <span class="font-medium text-white">Inter</span>
              <span
                class="rounded-full border border-[#a78bfa]/35 bg-[#a78bfa]/15 px-1.5 py-0 text-[9px] text-[#c4b5fd]"
              >
                App font
              </span>
            </div>
            <ChevronDown class="h-3 w-3 text-[#7b788b]" />
          </div>
        </div>

        <div>
          <div
            class="flex items-center gap-1.5 text-[10px] font-semibold tracking-wider text-[#9896a8] uppercase"
          >
            <GripHorizontal class="h-3 w-3" />
            <span>Header buttons</span>
          </div>
          <div class="mt-2 flex flex-wrap gap-1.5">
            <button
              v-for="chip in HEADER_ACTION_CHIPS"
              :key="chip.id"
              :ref="
                (el) => {
                  if (chip.id === 'filters') setTargetRef('btn-filters', el)
                  if (chip.id === 'search') setTargetRef('btn-search', el)
                }
              "
              type="button"
              :class="[
                'inline-flex cursor-pointer items-center gap-1 rounded-full border px-2 py-0.5 text-[10px] font-medium transition-colors',
                pinnedSet.has(chip.id)
                  ? 'border-[#a78bfa] bg-[#a78bfa]/18 text-[#e9d5ff]'
                  : 'border-white/10 bg-white/[0.04] text-[#c7c5d3] hover:border-white/20',
              ]"
              @click="togglePin(chip.id, true)"
            >
              <Check v-if="pinnedSet.has(chip.id)" class="h-2.5 w-2.5" />
              <Clock v-else-if="chip.id === 'history'" class="h-2.5 w-2.5 text-[#9896a8]" />
              <Globe v-else-if="chip.id === 'activities'" class="h-2.5 w-2.5 text-[#9896a8]" />
              <Reply v-else-if="chip.id === 'whispers'" class="h-2.5 w-2.5 text-[#9896a8]" />
              <SlidersHorizontal
                v-else-if="chip.id === 'filters'"
                class="h-2.5 w-2.5 text-[#9896a8]"
              />
              <Search v-else-if="chip.id === 'search'" class="h-2.5 w-2.5 text-[#9896a8]" />
              <Users v-else class="h-2.5 w-2.5 text-[#9896a8]" />
              <span>{{ chip.label }}</span>
            </button>
          </div>
          <div class="mt-1.5 text-[9.5px] text-[#7b788b]">Hidden buttons stay in the ⋯ menu.</div>
        </div>

        <div>
          <div
            class="flex items-center gap-1.5 text-[10px] font-semibold tracking-wider text-[#9896a8] uppercase"
          >
            <MessageSquare class="h-3 w-3" />
            <span>Layout</span>
          </div>
          <div class="mt-1.5 grid grid-cols-2 gap-2">
            <button
              :ref="(el) => setTargetRef('layout-modern', el)"
              type="button"
              :class="[
                'flex cursor-pointer flex-col items-center gap-1.5 rounded-lg border p-2 transition-colors',
                layoutMode === 'modern'
                  ? 'border-[#a78bfa] bg-[#a78bfa]/12 text-[#e9d5ff]'
                  : 'border-white/10 bg-[#141319] text-[#9896a8] hover:border-white/20',
              ]"
              @click="setLayout('modern', true)"
            >
              <div class="flex w-full items-center gap-1.5">
                <span class="h-2.5 w-2.5 shrink-0 rounded-full bg-white/25" />
                <div class="flex flex-1 flex-col gap-1">
                  <span class="h-1 w-2/3 rounded bg-[#a78bfa]/60" />
                  <span class="h-1 w-full rounded bg-white/15" />
                </div>
              </div>
              <span class="text-[10px] font-medium">Modern</span>
            </button>

            <button
              :ref="(el) => setTargetRef('layout-compact', el)"
              type="button"
              :class="[
                'flex cursor-pointer flex-col items-center gap-1.5 rounded-lg border p-2 transition-colors',
                layoutMode === 'compact'
                  ? 'border-[#a78bfa] bg-[#a78bfa]/12 text-[#e9d5ff]'
                  : 'border-white/10 bg-[#141319] text-[#9896a8] hover:border-white/20',
              ]"
              @click="setLayout('compact', true)"
            >
              <div class="flex w-full flex-col gap-1">
                <span class="h-1 w-full rounded bg-[#a78bfa]/60" />
                <span class="h-1 w-5/6 rounded bg-white/20" />
                <span class="h-1 w-full rounded bg-white/15" />
              </div>
              <span class="text-[10px] font-medium">Compact</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Animated Virtual Cursor -->
    <div
      v-if="cursorVisible"
      :class="[
        'pointer-events-none absolute top-0 left-0 z-30',
        cursorDragging
          ? ''
          : 'transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)]',
      ]"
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
