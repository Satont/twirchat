<script setup lang="ts">
import {
  Bell,
  Clock,
  CornerDownRight,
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

import type { ThemePreset } from '~/data/landing'

interface Props {
  preset: ThemePreset
}

defineProps<Props>()

interface ThemePreviewMessage {
  id: string
  initial: string
  avatarBg: string
  avatarText: string
  author: string
  authorColorDark: string
  authorColorLight: string
  time: string
  replyTo?: { author: string; text: string }
  text: string
  link?: string
}

const previewMessages: ThemePreviewMessage[] = [
  {
    id: 'tm-1',
    initial: 'B',
    avatarBg: '#93c5fd',
    avatarText: '#1e3a8a',
    author: 'bluejay',
    authorColorDark: '#7dd3fc',
    authorColorLight: '#0369a1',
    time: '20:42:00',
    text: 'What if the shop signs match the boats?',
  },
  {
    id: 'tm-2',
    initial: 'M',
    avatarBg: '#f9a8d4',
    avatarText: '#831843',
    author: 'mica',
    authorColorDark: '#f472b6',
    authorColorLight: '#be185d',
    time: '20:42:05',
    replyTo: { author: 'bluejay', text: 'What if the shop signs match the boats?' },
    text: 'Yes! That would tie the street together.',
  },
  {
    id: 'tm-3',
    initial: 'M',
    avatarBg: '#86efac',
    avatarText: '#14532d',
    author: 'moss',
    authorColorDark: '#86efac',
    authorColorLight: '#15803d',
    time: '20:42:10',
    text: 'Tiny hanging plants outside the bakery?',
  },
  {
    id: 'tm-4',
    initial: 'J',
    avatarBg: '#d8b4fe',
    avatarText: '#581c87',
    author: 'juniper',
    authorColorDark: '#c4b5fd',
    authorColorLight: '#6d28d9',
    time: '20:42:15',
    text: 'I put the color notes at ',
    link: 'https://twir.app/palette',
  },
  {
    id: 'tm-5',
    initial: 'R',
    avatarBg: '#fde68a',
    avatarText: '#78350f',
    author: 'reed',
    authorColorDark: '#fcd34d',
    authorColorLight: '#b45309',
    time: '20:42:22',
    text: 'Switching themes live while typing hex codes is so smooth.',
  },
]
</script>

<template>
  <div
    class="flex h-full w-full flex-col overflow-hidden rounded-xl border transition-colors duration-200 select-none"
    :style="{
      backgroundColor: preset.colors.bg,
      borderColor: preset.border,
      color: preset.colors.text,
    }"
  >
    <!-- Top App Navigation + Channel Tabs -->
    <div
      class="flex h-10 shrink-0 items-center justify-between border-b px-2.5 transition-colors duration-200"
      :style="{ backgroundColor: preset.navBg, borderColor: preset.border }"
    >
      <div class="flex items-center gap-1 min-w-0">
        <div class="flex items-center gap-0.5 pr-1.5">
          <span
            class="inline-flex h-7 w-7 items-center justify-center rounded-md"
            :style="{ backgroundColor: `${preset.colors.accent}24`, color: preset.colors.accent }"
          >
            <MessageSquare class="h-3.5 w-3.5" />
          </span>
          <span
            class="inline-flex h-7 w-7 items-center justify-center rounded-md"
            :style="{ color: preset.colors.muted }"
          >
            <Globe class="h-3.5 w-3.5" />
          </span>
          <span
            class="inline-flex h-7 w-7 items-center justify-center rounded-md"
            :style="{ color: preset.colors.muted }"
          >
            <Settings class="h-3.5 w-3.5" />
          </span>
          <span
            class="inline-flex h-7 w-7 items-center justify-center rounded-md"
            :style="{ color: preset.colors.muted }"
          >
            <Monitor class="h-3.5 w-3.5" />
          </span>
        </div>

        <div
          class="hidden items-center gap-1.5 px-2.5 text-xs sm:flex"
          :style="{ color: preset.colors.muted }"
        >
          <Home class="h-3.5 w-3.5" />
          <span>My channels</span>
        </div>

        <div
          class="flex h-10 items-center gap-1.5 border-b-2 px-2.5 text-xs font-medium transition-colors duration-200"
          :style="{
            backgroundColor: preset.colors.surface,
            borderColor: preset.colors.accent,
            color: preset.colors.text,
          }"
        >
          <span
            class="h-1.5 w-1.5 rounded-full"
            :style="{ backgroundColor: preset.colors.accent }"
          />
          <span>PixelHarbor</span>
          <span class="text-[11px]" :style="{ color: preset.colors.muted }">1.3K</span>
        </div>

        <span
          class="inline-flex h-7 w-7 items-center justify-center"
          :style="{ color: preset.colors.muted }"
        >
          <Plus class="h-3.5 w-3.5" />
        </span>
      </div>

      <div
        class="hidden items-center gap-1.5 text-[11px] sm:flex"
        :style="{ color: preset.colors.muted }"
      >
        <Search class="h-3 w-3" />
        <span>Search all</span>
      </div>
    </div>

    <!-- Channel Info + Toolbar -->
    <div
      class="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-3.5 py-2 transition-colors duration-200"
      :style="{ backgroundColor: preset.colors.bg, borderColor: preset.border }"
    >
      <div class="flex items-center gap-2 text-xs min-w-0">
        <span class="h-2 w-2 rounded-full bg-[#22c55e]" />
        <span class="font-semibold tracking-wide">PIXELHARBOR</span>
        <span class="font-medium text-[#22c55e]">1.3K</span>
        <span class="hidden truncate sm:inline" :style="{ color: preset.colors.muted }">
          Art · Building a tiny harbor town
        </span>
      </div>

      <div class="flex items-center gap-2" :style="{ color: preset.colors.muted }">
        <span class="font-mono text-[10px]">{{ preset.name }}</span>
        <Clock class="h-3 w-3" />
        <SlidersHorizontal class="h-3 w-3" />
        <Search class="h-3 w-3" />
        <Bell class="h-3 w-3" />
        <Pause class="h-3 w-3" />
        <Users class="hidden h-3 w-3 sm:inline" />
        <MoreVertical class="h-3 w-3" />
      </div>
    </div>

    <!-- Chat Rows -->
    <div class="flex-1 overflow-hidden">
      <div
        v-for="msg in previewMessages"
        :key="msg.id"
        class="flex items-start gap-2.5 border-t px-3.5 py-2.5 first:border-t-0 transition-colors duration-200"
        :style="{ borderColor: preset.divider }"
      >
        <span
          class="mt-0.5 inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-xs font-semibold"
          :style="{ backgroundColor: msg.avatarBg, color: msg.avatarText }"
        >
          {{ msg.initial }}
        </span>

        <div class="min-w-0 flex-1">
          <div
            v-if="msg.replyTo"
            class="mb-0.5 flex items-center gap-1 truncate text-[11px]"
            :style="{ color: preset.colors.muted }"
          >
            <CornerDownRight class="h-3 w-3 shrink-0" />
            <span class="font-medium" :style="{ color: preset.colors.text }">
              {{ msg.replyTo.author }}
            </span>
            <span class="truncate">: {{ msg.replyTo.text }}</span>
          </div>

          <div class="flex items-baseline gap-1.5">
            <span
              class="text-[13px] font-semibold"
              :style="{ color: preset.isLight ? msg.authorColorLight : msg.authorColorDark }"
            >
              {{ msg.author }}
            </span>
            <span class="text-[11px]" :style="{ color: preset.colors.muted }">{{ msg.time }}</span>
          </div>

          <p class="mt-0.5 text-[13px] leading-[1.45]" :style="{ color: preset.colors.text }">
            <span>{{ msg.text }}</span>
            <span v-if="msg.link" class="font-medium" :style="{ color: preset.colors.accent }">
              {{ msg.link }}
            </span>
          </p>
        </div>
      </div>
    </div>

    <!-- Composer Bar -->
    <div
      class="shrink-0 border-t p-2.5 transition-colors duration-200"
      :style="{ backgroundColor: preset.colors.surface, borderColor: preset.border }"
    >
      <div
        class="flex items-center gap-2 rounded-md border px-2.5 py-1.5 transition-colors duration-200"
        :style="{ backgroundColor: preset.colors.bg, borderColor: preset.border }"
      >
        <span
          class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded border"
          :style="{
            backgroundColor: `${preset.colors.accent}20`,
            borderColor: `${preset.colors.accent}55`,
            color: preset.colors.accent,
          }"
        >
          <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="currentColor">
            <path
              d="M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z"
            />
          </svg>
        </span>
        <span class="flex-1 text-xs" :style="{ color: preset.colors.muted }">
          Send a message...
        </span>
        <Smile class="h-4 w-4 shrink-0" :style="{ color: preset.colors.muted }" />
      </div>
    </div>
  </div>
</template>
