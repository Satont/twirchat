<script setup lang="ts">
import { Globe, MessageSquare, Monitor, Settings } from 'lucide-vue-next'
import { computed, onUnmounted, ref, watch } from 'vue'

import { usePreviewVisibility } from '~/composables/usePreviewVisibility'

type SceneId = 'lighthouse' | 'starting' | 'intermission'

interface ObsScene {
  id: SceneId
  name: string
  eyebrow: string
  subtitle: string
  glowClass: string
  borderClass: string
  accentText: string
}

interface ObsSource {
  id: string
  name: string
  visible: boolean
}

const DEFAULT_SCENE: ObsScene = {
  id: 'lighthouse',
  name: 'Lighthouse Build',
  eyebrow: 'PIXELHARBOR STUDIO',
  subtitle: 'Lighthouse Build',
  glowClass: 'from-[#0d2d35] via-[#0c1f27] to-[#0a131a]',
  borderClass: 'border-[#2dd4bf]/35',
  accentText: 'text-[#5eead4]',
}

const SCENES: ObsScene[] = [
  {
    id: 'intermission',
    name: 'Intermission',
    eyebrow: 'PIXELHARBOR STUDIO',
    subtitle: 'Be right back · Chatting',
    glowClass: 'from-[#231938] via-[#171226] to-[#0f0e16]',
    borderClass: 'border-[#a78bfa]/35',
    accentText: 'text-[#c4b5fd]',
  },
  {
    id: 'starting',
    name: 'Starting Soon',
    eyebrow: 'LIVE IN 02:45',
    subtitle: 'Starting Soon',
    glowClass: 'from-[#16213e] via-[#11182c] to-[#0c101b]',
    borderClass: 'border-[#60a5fa]/35',
    accentText: 'text-[#93c5fd]',
  },
  DEFAULT_SCENE,
]

const SCENE_ORDER: SceneId[] = ['lighthouse', 'starting', 'intermission']

const activeSceneId = ref<SceneId>('lighthouse')
const isLive = ref(true)
const isRecording = ref(false)
const panicMuted = ref(false)
const userInteracted = ref(false)

const sources = ref<ObsSource[]>([
  { id: 'chat-overlay', name: 'Chat Overlay', visible: true },
  { id: 'webcam', name: 'Camera', visible: true },
  { id: 'capture', name: 'Game Capture', visible: true },
])

const desktopLevel = ref(58)
const micLevel = ref(72)
const desktopSlider = ref(72)
const micSlider = ref(80)
const cpuUsage = ref('1.0%')

const activeScene = computed<ObsScene>(
  () => SCENES.find((s) => s.id === activeSceneId.value) ?? DEFAULT_SCENE,
)

const mixLevel = computed(() => {
  if (panicMuted.value) return 0
  return Math.min(96, Math.round((desktopLevel.value + micLevel.value) / 2))
})

function selectScene(id: SceneId): void {
  activeSceneId.value = id
  userInteracted.value = true
}

function toggleSource(id: string): void {
  sources.value = sources.value.map((src) =>
    src.id === id ? { ...src, visible: !src.visible } : src,
  )
  userInteracted.value = true
}

function togglePanicMute(): void {
  panicMuted.value = !panicMuted.value
}

const rootRef = ref<HTMLElement | null>(null)
const isVisible = usePreviewVisibility(rootRef)

let meterTick = 0
let sceneCycleIdx = 0
let meterTimer: ReturnType<typeof setInterval> | null = null
let sceneTimer: ReturnType<typeof setInterval> | null = null

const DESKTOP_WAVE = [48, 62, 54, 71, 46, 65, 58, 76, 52, 60]
const MIC_WAVE = [64, 82, 52, 74, 88, 60, 44, 78, 68, 56]
const CPU_READINGS = ['1.0%', '1.1%', '0.9%', '1.2%', '1.0%']

function stopAnimations(): void {
  if (meterTimer !== null) {
    clearInterval(meterTimer)
    meterTimer = null
  }
  if (sceneTimer !== null) {
    clearInterval(sceneTimer)
    sceneTimer = null
  }
}

function startAnimations(): void {
  if (meterTimer === null) {
    meterTimer = setInterval(() => {
      meterTick += 1
      if (panicMuted.value) {
        desktopLevel.value = 0
        micLevel.value = 0
      } else {
        desktopLevel.value = DESKTOP_WAVE[meterTick % DESKTOP_WAVE.length] ?? 55
        micLevel.value = MIC_WAVE[(meterTick + 3) % MIC_WAVE.length] ?? 65
      }
      if (meterTick % 5 === 0) {
        cpuUsage.value = CPU_READINGS[(meterTick / 5) % CPU_READINGS.length] ?? '1.0%'
      }
    }, 240)
  }

  if (sceneTimer === null) {
    sceneTimer = setInterval(() => {
      if (userInteracted.value) return
      sceneCycleIdx = (sceneCycleIdx + 1) % SCENE_ORDER.length
      const next = SCENE_ORDER[sceneCycleIdx]
      if (next) {
        activeSceneId.value = next
      }
    }, 4200)
  }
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
    class="flex h-full flex-col overflow-hidden rounded-2xl border border-[#2f2d39] bg-[#17161c] text-[#ecebf1] shadow-[0_24px_70px_-28px_rgba(0,0,0,0.9)] select-none [overflow-anchor:none]"
  >
    <!-- Top AppNavigation Bar (OBS icon active) -->
    <div
      class="flex h-10 shrink-0 items-center gap-1.5 border-b border-[#2f2d39] bg-[#1c1b22] px-2.5"
    >
      <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
        <MessageSquare class="h-3.5 w-3.5" />
      </span>
      <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
        <Globe class="h-3.5 w-3.5" />
      </span>
      <span class="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#9896a8]">
        <Settings class="h-3.5 w-3.5" />
      </span>
      <span
        class="inline-flex h-7 w-7 items-center justify-center rounded-md bg-[#2a2835] text-[#a78bfa]"
      >
        <Monitor class="h-3.5 w-3.5" />
      </span>
    </div>

    <!-- Header & Connection Bar (1-to-1 GPUIX ObsRemoteController.tsx) -->
    <div class="flex shrink-0 flex-col gap-2 border-b border-[#2f2d39] px-3.5 py-3">
      <div class="flex items-start justify-between gap-2">
        <div>
          <div class="text-[15px] font-bold text-[#ecebf1]">OBS Remote</div>
          <div class="mt-0.5 text-[10.5px] font-medium text-[#4ade80]">
            Connected · OBS 33.0.0 · Streaming PC
          </div>
        </div>
        <span
          class="rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2.5 py-1 text-[10.5px] font-medium text-[#ecebf1]"
        >
          Add connection
        </span>
      </div>

      <div class="flex flex-wrap items-center gap-1.5 text-[10.5px]">
        <span class="rounded-md bg-[#a78bfa] px-2.5 py-1 font-semibold text-[#17161c]">
          Streaming PC
        </span>
        <span class="rounded-md bg-[#a78bfa] px-2.5 py-1 font-semibold text-[#17161c]">
          Disconnect
        </span>
        <span class="rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2.5 py-1 text-[#ecebf1]">
          Edit
        </span>
        <span
          class="rounded-md border border-[#ef4444]/35 bg-[#ef4444]/10 px-2.5 py-1 text-[#fca5a5]"
        >
          Remove
        </span>
      </div>
    </div>

    <!-- Main OBS Remote Body -->
    <div class="flex flex-1 flex-col justify-between gap-2.5 p-3.5">
      <!-- Stream / Record Toolbar -->
      <div class="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          :class="[
            'inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 text-[11px] font-semibold transition',
            isLive
              ? 'bg-[#a78bfa] text-[#17161c]'
              : 'border border-[#2f2d39] bg-[#1f1e26] text-[#ecebf1]',
          ]"
          @click="isLive = !isLive"
        >
          <span v-if="isLive" class="h-1.5 w-1.5 animate-pulse rounded-full bg-[#ef4444]" />
          <span>{{ isLive ? 'Go live' : 'Stop live' }}</span>
        </button>

        <button
          type="button"
          :class="[
            'cursor-pointer rounded-md border px-2.5 py-1 text-[11px] font-medium transition',
            isRecording
              ? 'border-[#ef4444]/50 bg-[#ef4444]/20 text-[#fca5a5]'
              : 'border-[#2f2d39] bg-[#1f1e26] text-[#ecebf1] hover:border-[#4b485c]',
          ]"
          @click="isRecording = !isRecording"
        >
          {{ isRecording ? 'Rec ●' : 'Record' }}
        </button>

        <span
          class="rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2 py-1 text-[10.5px] text-[#9896a8]"
        >
          Pause
        </span>
        <span
          class="rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2 py-1 text-[10.5px] text-[#ecebf1]"
        >
          Virtual camera
        </span>
        <span
          class="rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2 py-1 text-[10.5px] text-[#ecebf1]"
        >
          Replay buffer
        </span>
        <span
          class="hidden rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2 py-1 text-[10.5px] text-[#ecebf1] sm:inline-block"
        >
          Studio mode
        </span>
      </div>

      <!-- Program Canvas + Scenes / Sources Grid -->
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-12">
        <!-- Left: PROGRAM Preview -->
        <div class="flex flex-col sm:col-span-7">
          <div class="mb-1.5 flex items-center justify-between text-[10px]">
            <span class="font-semibold tracking-wide text-[#f87171]">
              PROGRAM · {{ activeScene.name }}
            </span>
            <span class="font-mono text-[#8d8a9c]">1080p60</span>
          </div>

          <div
            class="relative aspect-[16/10] w-full overflow-hidden rounded-xl border border-[#2f2d39] bg-[#0b1017]"
          >
            <Transition name="obs-scene" mode="out-in">
              <div
                :key="activeScene.id"
                :class="[
                  'flex h-full w-full items-center justify-center bg-gradient-to-br p-4',
                  activeScene.glowClass,
                ]"
              >
                <div
                  :class="[
                    'flex h-full w-full flex-col items-center justify-center rounded-lg border bg-black/20 px-4 text-center backdrop-blur-[2px]',
                    activeScene.borderClass,
                  ]"
                >
                  <div
                    :class="[
                      'font-mono text-[9px] font-semibold tracking-[0.22em] uppercase',
                      activeScene.accentText,
                    ]"
                  >
                    {{ activeScene.eyebrow }}
                  </div>
                  <div class="mt-1.5 text-lg font-bold tracking-tight text-white sm:text-xl">
                    {{ activeScene.subtitle }}
                  </div>
                </div>
              </div>
            </Transition>
          </div>

          <div class="mt-1.5 font-mono text-[10px] text-[#8d8a9c]">
            60.0 FPS · CPU {{ cpuUsage }} · 0 skipped frames · 1.0 GB free
          </div>
        </div>

        <!-- Right: Scenes & Sources -->
        <div class="flex flex-col justify-between gap-2.5 sm:col-span-5">
          <div>
            <div class="mb-1.5 flex items-center justify-between">
              <span class="text-[11px] font-semibold text-white">Scenes</span>
              <span class="text-[10px] text-[#8d8a9c]">Click to switch</span>
            </div>
            <div class="flex flex-col gap-1.5">
              <button
                v-for="scene in SCENES"
                :key="scene.id"
                type="button"
                :class="[
                  'w-full cursor-pointer rounded-md border px-2.5 py-1.5 text-left text-[11px] font-medium transition',
                  activeSceneId === scene.id
                    ? 'border-[#a78bfa] bg-[#a78bfa] font-semibold text-[#17161c]'
                    : 'border-[#34323f] bg-[#211f2a] text-[#d4d2df] hover:border-[#4b485c]',
                ]"
                @click="selectScene(scene.id)"
              >
                {{ activeSceneId === scene.id ? `PROGRAM · ${scene.name}` : scene.name }}
              </button>
            </div>
          </div>

          <div>
            <div class="mb-1 flex items-center justify-between">
              <span class="text-[11px] font-semibold text-white">Sources</span>
              <span class="font-mono text-[10px] text-[#8d8a9c]">{{ sources.length }}</span>
            </div>
            <div class="flex flex-col gap-1">
              <button
                v-for="src in sources"
                :key="src.id"
                type="button"
                :class="[
                  'w-full cursor-pointer rounded-md border px-2.5 py-1 text-left text-[10.5px] font-medium transition',
                  src.visible
                    ? 'border-[#a78bfa] bg-[#a78bfa] font-semibold text-[#17161c]'
                    : 'border-[#2f2d39] bg-[#1f1e26] text-[#9896a8] hover:border-[#464357]',
                ]"
                @click="toggleSource(src.id)"
              >
                {{ src.visible ? `● ${src.name}` : `○ ${src.name}` }}
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- Audio Mixer Section -->
      <div class="border-t border-[#2b2935] pt-2.5">
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-2.5">
            <span class="text-xs font-semibold text-white">Audio mixer</span>
            <div class="hidden h-1.5 w-24 overflow-hidden rounded-full bg-[#262432] sm:block">
              <div
                class="h-full rounded-full bg-gradient-to-r from-[#34d399] via-[#fbbf24] to-[#f87171] transition-all duration-200"
                :style="{ width: `${mixLevel}%` }"
              />
            </div>
          </div>

          <button
            type="button"
            :class="[
              'cursor-pointer rounded-md border px-2.5 py-1 text-[10px] font-semibold transition',
              panicMuted
                ? 'border-[#ef4444] bg-[#ef4444] text-white'
                : 'border-[#f87171]/35 bg-[#2a1c20] text-[#fca5a5] hover:bg-[#3a2328]',
            ]"
            @click="togglePanicMute"
          >
            {{ panicMuted ? 'Muted (click to unmute)' : 'Panic mute' }}
          </button>
        </div>

        <div class="mt-2 grid grid-cols-2 gap-2.5">
          <!-- Desktop Audio (1-to-1 GPUIX obs-remote/Mixer.tsx) -->
          <div class="rounded-[7px] bg-[#1f1e26] p-2.5">
            <div class="text-[11.5px] font-semibold text-[#ecebf1]">Desktop Audio</div>
            <div class="text-[9.5px] text-[#9896a8]">Global · Output</div>
            <!-- Stereo VU Meter (exact GPUIX threshold colors) -->
            <div class="mt-1.5 space-y-[3px]">
              <div class="h-[7px] w-full overflow-hidden rounded-[2px] bg-[#2f2d39]">
                <div
                  class="h-full transition-all duration-200"
                  :class="
                    desktopLevel >= 82
                      ? 'bg-[#ef4444]'
                      : desktopLevel >= 65
                        ? 'bg-[#eab308]'
                        : 'bg-[#22c55e]'
                  "
                  :style="{ width: `${desktopLevel}%` }"
                />
              </div>
              <div class="h-[7px] w-full overflow-hidden rounded-[2px] bg-[#2f2d39]">
                <div
                  class="h-full transition-all duration-200"
                  :class="
                    desktopLevel - 6 >= 82
                      ? 'bg-[#ef4444]'
                      : desktopLevel - 6 >= 65
                        ? 'bg-[#eab308]'
                        : 'bg-[#22c55e]'
                  "
                  :style="{ width: `${Math.max(0, desktopLevel - 6)}%` }"
                />
              </div>
            </div>
            <!-- dB Input + Set row -->
            <div class="mt-2 flex items-center gap-1.5 text-[10px]">
              <span
                class="w-16 rounded border border-[#2f2d39] bg-[#17161c] px-1.5 py-0.5 font-mono text-[#ecebf1]"
              >
                {{ panicMuted ? 'MUTED' : '-12.0' }}
              </span>
              <span class="text-[#9896a8]">dB</span>
              <span
                class="rounded border border-[#2f2d39] bg-[#262530] px-1.5 py-0.5 text-[#9896a8]"
              >
                Set
              </span>
            </div>
            <!-- Volume fader track -->
            <div class="relative mt-2 h-1.5 w-full rounded-full bg-[#2f2d39]">
              <div
                class="h-full rounded-full bg-[#a78bfa]"
                :style="{ width: `${panicMuted ? 0 : desktopSlider}%` }"
              />
              <span
                class="absolute top-1/2 h-3 w-3 -translate-x-1/2 -translate-y-1/2 rounded-full bg-white shadow"
                :style="{ left: `${panicMuted ? 0 : desktopSlider}%` }"
              />
            </div>
          </div>

          <!-- Microphone (1-to-1 GPUIX obs-remote/Mixer.tsx) -->
          <div class="rounded-[7px] bg-[#1f1e26] p-2.5">
            <div class="text-[11.5px] font-semibold text-[#ecebf1]">Microphone</div>
            <div class="text-[9.5px] text-[#9896a8]">Active · Output</div>
            <!-- Stereo VU Meter (exact GPUIX threshold colors) -->
            <div class="mt-1.5 space-y-[3px]">
              <div class="h-[7px] w-full overflow-hidden rounded-[2px] bg-[#2f2d39]">
                <div
                  class="h-full transition-all duration-200"
                  :class="
                    micLevel >= 82
                      ? 'bg-[#ef4444]'
                      : micLevel >= 65
                        ? 'bg-[#eab308]'
                        : 'bg-[#22c55e]'
                  "
                  :style="{ width: `${micLevel}%` }"
                />
              </div>
              <div class="h-[7px] w-full overflow-hidden rounded-[2px] bg-[#2f2d39]">
                <div
                  class="h-full transition-all duration-200"
                  :class="
                    micLevel - 5 >= 82
                      ? 'bg-[#ef4444]'
                      : micLevel - 5 >= 65
                        ? 'bg-[#eab308]'
                        : 'bg-[#22c55e]'
                  "
                  :style="{ width: `${Math.max(0, micLevel - 5)}%` }"
                />
              </div>
            </div>
            <!-- dB Input + Set row -->
            <div class="mt-2 flex items-center gap-1.5 text-[10px]">
              <span
                class="w-16 rounded border border-[#2f2d39] bg-[#17161c] px-1.5 py-0.5 font-mono text-[#ecebf1]"
              >
                {{ panicMuted ? 'MUTED' : '-6.5' }}
              </span>
              <span class="text-[#9896a8]">dB</span>
              <span
                class="rounded border border-[#2f2d39] bg-[#262530] px-1.5 py-0.5 text-[#9896a8]"
              >
                Set
              </span>
            </div>
            <!-- Volume fader track -->
            <div class="relative mt-2 h-1.5 w-full rounded-full bg-[#2f2d39]">
              <div
                class="h-full rounded-full bg-[#a78bfa]"
                :style="{ width: `${panicMuted ? 0 : micSlider}%` }"
              />
              <span
                class="absolute top-1/2 h-3 w-3 -translate-x-1/2 -translate-y-1/2 rounded-full bg-white shadow"
                :style="{ left: `${panicMuted ? 0 : micSlider}%` }"
              />
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.obs-scene-enter-active,
.obs-scene-leave-active {
  transition:
    opacity 0.25s ease,
    transform 0.25s ease;
}

.obs-scene-enter-from {
  opacity: 0;
  transform: scale(0.985);
}

.obs-scene-leave-to {
  opacity: 0;
  transform: scale(1.015);
}
</style>
