<script setup lang="ts">
import {
  Bell,
  Globe,
  Home,
  MessageSquare,
  MoreVertical,
  Pause,
  Plus,
  Reply,
  Search,
  Send,
  Settings,
  Smile,
} from 'lucide-vue-next'

import type { ThemePreset } from '@/data/landing'

import { PREVIEW_MESSAGES } from './consts'

interface Props {
  preset: ThemePreset
}

defineProps<Props>()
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
            <MessageSquare class="h-4 w-4" />
          </span>
          <span
            class="inline-flex h-7 w-7 items-center justify-center rounded-md"
            :style="{ color: preset.colors.muted }"
          >
            <Globe class="h-4 w-4" />
          </span>
          <span
            class="inline-flex h-7 w-7 items-center justify-center rounded-md"
            :style="{ color: preset.colors.muted }"
          >
            <Settings class="h-4 w-4" />
          </span>
        </div>
        <span class="mx-1 h-4 w-px shrink-0" :style="{ backgroundColor: preset.border }" />
        <span
          class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md"
          :style="{ color: preset.colors.text }"
        >
          <Search class="h-3.5 w-3.5" />
        </span>

        <div
          class="mt-1.5 hidden items-center gap-[5px] px-[9px] pt-[5px] pb-[4px] text-xs font-medium sm:flex"
          :style="{ color: preset.colors.muted }"
        >
          <Home class="h-[13px] w-[13px]" />
          <span>My channels</span>
        </div>

        <div
          class="relative mt-1.5 flex items-center gap-[5px] rounded-t-[6px] border-b-2 px-[9px] pt-[5px] pb-[4px] text-xs font-medium transition-colors duration-200"
          :style="{
            backgroundColor: `${preset.colors.accent}1a`,
            borderColor: preset.colors.accent,
            color: preset.colors.accent,
          }"
        >
          <span
            class="absolute top-[3px] left-[2px] h-[5px] w-[5px] rounded-full"
            :style="{ backgroundColor: preset.colors.accent }"
          />
          <span>satont</span>
        </div>

        <span
          class="inline-flex h-7 w-7 items-center justify-center"
          :style="{ color: preset.colors.muted }"
        >
          <Plus class="h-3.5 w-3.5" />
        </span>
      </div>
    </div>
    <div
      class="flex min-h-[34px] shrink-0 flex-wrap items-center justify-between gap-2 border-b py-1 pr-2 pl-2.5 transition-colors duration-200"
      :style="{ backgroundColor: preset.colors.bg, borderColor: preset.border }"
    >
      <div class="flex min-w-0 items-center gap-1.5 text-[11px]">
        <span class="h-[7px] w-[7px] shrink-0 rounded-full bg-[#22c55e]" />
        <span class="opacity-60" :style="{ color: preset.colors.muted }">·</span>
        <span class="font-semibold text-[#22c55e]">1.3K</span>
        <span class="hidden opacity-60 sm:inline" :style="{ color: preset.colors.muted }">·</span>
        <span class="hidden truncate sm:inline" :style="{ color: preset.colors.muted }">
          Software &amp; Game Dev · TwirChat
        </span>
      </div>

      <div class="flex items-center gap-2" :style="{ color: preset.colors.muted }">
        <Pause class="h-3.5 w-3.5" />
        <Bell class="h-3.5 w-3.5" />
        <MoreVertical class="h-3.5 w-3.5" />
      </div>
    </div>
    <div class="flex flex-1 flex-col justify-end overflow-hidden">
      <div
        v-for="msg in PREVIEW_MESSAGES"
        :key="msg.id"
        class="flex items-start gap-2.5 border-t px-3.5 py-2.5 first:border-t-0 transition-colors duration-200"
        :style="{ borderColor: preset.divider }"
      >
        <ChatUserAvatar
          :name="msg.author"
          size-class="mt-0.5 h-7 w-7"
          :fallback-bg="msg.avatarBg"
          :fallback-text="msg.avatarText"
        />

        <div class="min-w-0 flex-1">
          <div
            v-if="msg.replyTo"
            class="mb-0.5 flex items-center gap-1 truncate text-[11px]"
            :style="{ color: preset.colors.muted }"
          >
            <Reply class="h-3 w-3 shrink-0" />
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
            <span
              v-if="msg.replyTo"
              class="mr-1.5 inline-flex items-center gap-1 rounded-full border py-0 pr-2 pl-0.5 align-middle text-[12px] font-medium"
              :style="{
                borderColor: preset.border,
                backgroundColor: preset.colors.surface,
                color: preset.colors.accent,
              }"
            >
              <ChatUserAvatar :name="msg.replyTo.author" size-class="h-4 w-4" />
              <span>@{{ msg.replyTo.author }}</span>
            </span>
            <span>{{ msg.text }}</span>
            <span
              v-if="msg.link"
              class="font-medium underline underline-offset-2"
              :style="{ color: preset.colors.accent }"
            >
              {{ msg.link }}
            </span>
          </p>
        </div>
      </div>
    </div>
    <div
      class="flex min-h-[38px] shrink-0 items-center gap-1.5 border-t px-1.5 py-1 transition-colors duration-200"
      :style="{ backgroundColor: preset.colors.bg, borderColor: preset.border }"
    >
      <div
        class="flex shrink-0 items-center border-r pr-[5px]"
        :style="{ borderColor: preset.border }"
      >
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
      <span class="flex-1 text-[13px] opacity-60" :style="{ color: preset.colors.muted }">
        Send a message...
      </span>
      <span
        class="inline-flex h-7 w-7 shrink-0 items-center justify-center"
        :style="{ color: preset.colors.muted }"
      >
        <Smile class="h-4 w-4" />
      </span>
      <span
        class="inline-flex h-7 w-7 shrink-0 items-center justify-center opacity-45"
        :style="{ color: preset.colors.muted }"
      >
        <Send class="h-[15px] w-[15px]" />
      </span>
    </div>
  </div>
</template>
