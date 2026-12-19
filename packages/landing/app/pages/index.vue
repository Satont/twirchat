<script setup lang="ts">
import {
  ArrowUpRight,
  Columns2,
  Download,
  Gift,
  Radio,
  Search,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Users,
  Zap,
} from 'lucide-vue-next'
import { computed, onMounted, ref } from 'vue'

import {
  BOT_INTEGRATIONS,
  DOWNLOAD_TARGETS,
  RELEASES_URL,
  SPEC_METRICS,
  THEME_PRESETS,
  type OsId,
} from '~/data/landing'

useHead({
  title: 'TwirChat — Native Desktop Chat for Twitch, Kick, VK Video Live & YouTube',
})

const runtimeConfig = useRuntimeConfig()

function assetUrl(path: string): string {
  const base = runtimeConfig.app.baseURL.endsWith('/')
    ? runtimeConfig.app.baseURL
    : `${runtimeConfig.app.baseURL}/`
  return `${base}${path.replace(/^\/+/, '')}`
}

const selectedThemeId = ref<string>(THEME_PRESETS[0]?.id ?? 'default-dark')
const detectedOs = ref<OsId | null>(null)

const activeThemePreset = computed(
  () => THEME_PRESETS.find((preset) => preset.id === selectedThemeId.value) ?? THEME_PRESETS[0],
)

function selectTheme(id: string): void {
  selectedThemeId.value = id
}

const heroDownloadLabel: Record<OsId, string> = {
  linux: 'Download for Linux (AppImage)',
  windows: 'Download for Windows (.exe)',
  macos: 'Download for macOS (.pkg)',
}

function detectClientOs(): OsId | null {
  if (typeof navigator === 'undefined') return null
  const ua = navigator.userAgent.toLowerCase()
  const platform = navigator.platform.toLowerCase()
  if (platform.includes('mac') || ua.includes('mac os') || ua.includes('macintosh')) {
    return 'macos'
  }
  if (platform.includes('win') || ua.includes('windows')) {
    return 'windows'
  }
  if (platform.includes('linux') || ua.includes('linux')) {
    return 'linux'
  }
  return null
}

onMounted(() => {
  detectedOs.value = detectClientOs()
})
</script>

<template>
  <div class="min-h-screen bg-canvas text-white">
    <SiteHeader />

    <main>
      <!-- HERO SECTION -->
      <section class="twir-hero-glow relative overflow-hidden border-b border-white/[0.08]">
        <div class="mx-auto max-w-7xl px-4 py-16 sm:px-6 lg:px-8 lg:py-24">
          <div class="grid grid-cols-1 items-center gap-12 lg:grid-cols-12 lg:gap-10">
            <!-- Left Column: Copy & CTAs -->
            <div class="flex flex-col items-start text-left lg:col-span-7">
              <!-- Announcement Pill -->
              <div class="flex flex-wrap items-center gap-2.5">
                <UiBadge variant="brand" dot>Native client</UiBadge>
              </div>

              <h1
                class="mt-6 max-w-2xl text-4xl font-bold tracking-tight text-white sm:text-5xl lg:text-[56px] lg:leading-[1.08]"
              >
                Read every stream chat like never before
              </h1>

              <p class="mt-6 max-w-xl text-base leading-relaxed text-ink-muted sm:text-lg">
                TwirChat is a free, GPU-accelerated desktop chat client for streamers, moderators,
                and viewers. Combine Twitch, Kick, VK Video Live, and YouTube in one fast window —
                with inline AutoMod, donations, 7TV emotes, and OBS Remote.
              </p>

              <!-- Platforms Row (exact twir.app logos & YouTube brand sizing) -->
              <div class="mt-7">
                <PlatformStrip />
              </div>

              <!-- Auto-detected OS Download CTA + All downloads link -->
              <div class="mt-9 flex flex-col items-start gap-2.5">
                <UiButton :href="RELEASES_URL" variant="primary" size="lg">
                  <Download class="h-4 w-4" />
                  <span>{{
                    detectedOs ? heroDownloadLabel[detectedOs] : 'Download TwirChat'
                  }}</span>
                </UiButton>
                <a
                  href="#download"
                  class="inline-flex items-center gap-1 pl-0.5 text-xs font-medium text-ink-muted transition hover:text-white"
                >
                  <span>All downloads</span>
                  <ArrowUpRight class="h-3.5 w-3.5" />
                </a>
              </div>
            </div>

            <!-- Right Column: Single Narrow Crisp Chat -->
            <div class="lg:col-span-5">
              <HeroChatPreview />
            </div>
          </div>
        </div>
      </section>

      <!-- PERFORMANCE & SPECS STRIP -->
      <section class="border-b border-white/[0.08] bg-surface/40">
        <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
          <div
            class="grid grid-cols-1 divide-y divide-white/[0.08] sm:grid-cols-2 sm:divide-y-0 lg:grid-cols-4 lg:divide-x"
          >
            <div
              v-for="metric in SPEC_METRICS"
              :key="metric.label"
              class="py-7 sm:px-6 first:sm:pl-0 last:lg:pr-0"
            >
              <div class="font-mono text-xl font-bold text-white sm:text-2xl">
                {{ metric.value }}
              </div>
              <div class="mt-1 text-sm font-medium text-ink-secondary">{{ metric.label }}</div>
              <div class="mt-1 text-xs text-ink-subtle">{{ metric.detail }}</div>
            </div>
          </div>
        </div>
      </section>

      <!-- WORKSPACES & MULTI-ACCOUNT -->
      <section id="workspaces" class="border-b border-white/[0.08] py-20 lg:py-28">
        <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
          <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
            <div class="flex flex-col justify-between gap-6 lg:col-span-5">
              <UiSectionHeader
                title="Workspaces & Accounts"
                description="Split panes with per-pane sender accounts. Read your connected Twitch, YouTube, Kick, and VK Video Live channels together in My channels, or arrange movable split panes and tabs."
              />

              <div class="grid flex-1 grid-rows-3 gap-3.5">
                <div
                  class="flex flex-col justify-center rounded-2xl border border-white/[0.08] bg-surface p-4 transition hover:border-brand/40"
                >
                  <div class="flex items-center gap-2.5">
                    <span
                      class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                    >
                      <Users class="h-4 w-4" />
                    </span>
                    <h3 class="text-sm font-semibold text-white">Multi-account per pane</h3>
                  </div>
                  <p class="mt-2 text-xs leading-relaxed text-ink-muted">
                    Open the same chat in two panes and send as
                    <code class="text-brand-soft">@pixelharbor</code> on the left and
                    <code class="text-brand-soft">@harbormod</code> on the right.
                  </p>
                </div>

                <div
                  class="flex flex-col justify-center rounded-2xl border border-white/[0.08] bg-surface p-4 transition hover:border-brand/40"
                >
                  <div class="flex items-center gap-2.5">
                    <span
                      class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                    >
                      <Sparkles class="h-4 w-4" />
                    </span>
                    <h3 class="text-sm font-semibold text-white">7TV, BTTV &amp; FFZ built in</h3>
                  </div>
                  <p class="mt-2 text-xs leading-relaxed text-ink-muted">
                    Platform emotes, favorites, emote and command completion, replies, and 7TV name
                    paints out of the box.
                  </p>
                </div>

                <div
                  class="flex flex-col justify-center rounded-2xl border border-white/[0.08] bg-surface p-4 transition hover:border-brand/40"
                >
                  <div class="flex items-center gap-2.5">
                    <span
                      class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                    >
                      <Search class="h-4 w-4" />
                    </span>
                    <h3 class="text-sm font-semibold text-white">
                      Filters, search &amp; translation
                    </h3>
                  </div>
                  <p class="mt-2 text-xs leading-relaxed text-ink-muted">
                    Highlights, ignores, mention alerts, history export, and automatic message
                    translation across open chats.
                  </p>
                </div>
              </div>
            </div>

            <div class="lg:col-span-7">
              <div
                class="flex h-full items-center justify-center overflow-hidden rounded-2xl border border-white/[0.1] bg-[#0D0D12] p-2 shadow-[0_24px_70px_-28px_rgba(0,0,0,0.85)]"
              >
                <img
                  :src="assetUrl('images/pane-accounts.png')"
                  alt="The same Twitch chat in two panes with different senders and the account picker open"
                  class="h-full w-full rounded-xl object-contain"
                />
              </div>
            </div>
          </div>
        </div>
      </section>

      <!-- MODERATION & DONATIONS -->
      <section id="moderation" class="border-b border-white/[0.08] bg-surface/30 py-20 lg:py-28">
        <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
          <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
            <div class="order-2 lg:order-1 lg:col-span-7">
              <div
                class="flex h-full items-center justify-center overflow-hidden rounded-2xl border border-white/[0.1] bg-[#0D0D12] p-2 shadow-[0_24px_70px_-28px_rgba(0,0,0,0.85)]"
              >
                <img
                  :src="assetUrl('images/automod-and-donationalerts.png')"
                  alt="My channels with a Twitch AutoMod hold and DonationAlerts notification"
                  class="h-full w-full rounded-xl object-contain"
                />
              </div>
            </div>

            <div class="order-1 flex flex-col justify-between gap-6 lg:order-2 lg:col-span-5">
              <UiSectionHeader
                title="Moderation & Donations"
                description="Moderate inline without leaving the chat. Handle busy raids calmly with inline Twitch AutoMod holds and native donation alerts right in your feed."
              />

              <div class="grid flex-1 grid-rows-2 gap-3.5">
                <div
                  class="flex flex-col justify-center rounded-2xl border border-white/[0.08] bg-surface p-5 transition hover:border-brand/40"
                >
                  <div class="flex items-center gap-2.5">
                    <span
                      class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                    >
                      <ShieldCheck class="h-4 w-4" />
                    </span>
                    <h3 class="text-sm font-semibold text-white">
                      Inline Twitch AutoMod &amp; actions
                    </h3>
                  </div>
                  <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                    Select Allow or Deny directly on held AutoMod rows without switching windows,
                    plus delete, timeout, and ban tools across Twitch and Kick.
                  </p>
                </div>

                <div
                  class="flex flex-col justify-center rounded-2xl border border-white/[0.08] bg-surface p-5 transition hover:border-brand/40"
                >
                  <div class="flex items-center justify-between gap-2">
                    <div class="flex items-center gap-2.5">
                      <span
                        class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-warning/30 bg-warning/12 text-warning"
                      >
                        <Gift class="h-4 w-4" />
                      </span>
                      <h3 class="text-sm font-semibold text-white">
                        DonationAlerts &amp; DonatePay
                      </h3>
                    </div>
                    <UiBadge variant="warning">Live alerts</UiBadge>
                  </div>
                  <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                    Connect DonationAlerts or DonatePay in Settings to see tips alongside messages
                    in My channels — and optionally share them with viewers using TwirChat.
                  </p>
                </div>
              </div>
            </div>
          </div>
        </div>
      </section>

      <!-- USER CARDS & HISTORY -->
      <section id="user-cards" class="border-b border-white/[0.08] py-20 lg:py-28">
        <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
          <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
            <div class="flex flex-col justify-between gap-6 lg:col-span-5">
              <UiSectionHeader
                title="User Cards & Chat History"
                description="Click any username to inspect their profile, moderation status, private notes, and full channel message history — without losing your place in chat."
              />

              <div class="grid flex-1 grid-rows-2 gap-3.5">
                <div
                  class="flex flex-col justify-center rounded-2xl border border-white/[0.08] bg-surface p-5 transition hover:border-brand/40"
                >
                  <div class="flex items-center gap-2.5">
                    <span
                      class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                    >
                      <Users class="h-4 w-4" />
                    </span>
                    <h3 class="text-sm font-semibold text-white">
                      Profile, notes &amp; message history
                    </h3>
                  </div>
                  <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                    Review past messages in the channel, check account details, leave private
                    moderator notes, and trigger timeouts or bans right from the card.
                  </p>
                </div>

                <div
                  class="flex flex-col justify-center rounded-2xl border border-white/[0.08] bg-surface p-5 transition hover:border-brand/40"
                >
                  <div class="flex items-center gap-2.5">
                    <span
                      class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                    >
                      <Columns2 class="h-4 w-4" />
                    </span>
                    <h3 class="text-sm font-semibold text-white">Pin over chat or pop out</h3>
                  </div>
                  <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                    Keep important user cards pinned above your panes while moderating, or open them
                    in a dedicated native window alongside your chat.
                  </p>
                </div>
              </div>
            </div>

            <div class="lg:col-span-7">
              <div
                class="flex h-full items-center justify-center overflow-hidden rounded-2xl border border-white/[0.1] bg-[#0D0D12] p-2 shadow-[0_24px_70px_-28px_rgba(0,0,0,0.85)]"
              >
                <img
                  :src="assetUrl('images/user-card.png')"
                  alt="TwirChat user card with profile, moderation, notes, and history tabs"
                  class="h-full w-full rounded-xl object-contain"
                />
              </div>
            </div>
          </div>
        </div>
      </section>

      <!-- OBS REMOTE & STREAM TOOLS -->
      <section id="obs" class="border-b border-white/[0.08] bg-surface/30 py-20 lg:py-28">
        <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
          <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
            <div class="order-2 lg:order-1 lg:col-span-7">
              <div
                class="flex h-full items-center justify-center overflow-hidden rounded-2xl border border-white/[0.1] bg-[#0D0D12] p-2 shadow-[0_24px_70px_-28px_rgba(0,0,0,0.85)]"
              >
                <img
                  :src="assetUrl('images/obs-remote.png')"
                  alt="OBS Remote with a connected profile, scene controls, and an audio mixer"
                  class="h-full w-full rounded-xl object-contain"
                />
              </div>
            </div>

            <div class="order-1 flex flex-col justify-between gap-6 lg:order-2 lg:col-span-5">
              <UiSectionHeader
                title="OBS Remote & Stream Controls"
                description="Control OBS scenes, audio, and stream overlays directly over OBS WebSocket without installing extra plugins. Manage your broadcast and chat from one native window."
              />

              <div class="grid flex-1 grid-rows-3 gap-3.5">
                <div
                  class="flex flex-col justify-center rounded-2xl border border-white/[0.08] bg-surface p-5 transition hover:border-brand/40"
                >
                  <div class="flex items-center gap-2.5">
                    <span
                      class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
                    >
                      <SlidersHorizontal class="h-4 w-4" />
                    </span>
                    <h3 class="text-sm font-semibold text-white">
                      Scenes, sources &amp; audio mixer
                    </h3>
                  </div>
                  <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                    Switch scenes, toggle individual sources, adjust microphone and desktop audio
                    levels, and start or stop streaming and recording directly from TwirChat.
                  </p>
                </div>

                <div
                  class="flex flex-col justify-center rounded-2xl border border-white/[0.08] bg-surface p-5 transition hover:border-brand/40"
                >
                  <div class="flex items-center gap-2.5">
                    <span
                      class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-success/30 bg-success/12 text-success"
                    >
                      <Radio class="h-4 w-4" />
                    </span>
                    <h3 class="text-sm font-semibold text-white">
                      Built-in local OBS chat overlay
                    </h3>
                  </div>
                  <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                    Copy the ready-made browser source URL (<code
                      class="font-mono text-[11px] text-brand-soft"
                      >localhost:45823</code
                    >) to put live multi-platform chat straight onto your stream with zero external
                    hosting.
                  </p>
                </div>

                <div
                  class="flex flex-col justify-center rounded-2xl border border-white/[0.08] bg-surface p-5 transition hover:border-brand/40"
                >
                  <div class="flex items-center gap-2.5">
                    <span
                      class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-warning/30 bg-warning/12 text-warning"
                    >
                      <Zap class="h-4 w-4" />
                    </span>
                    <h3 class="text-sm font-semibold text-white">
                      Polls, predictions &amp; stream info
                    </h3>
                  </div>
                  <p class="mt-2.5 text-xs leading-relaxed text-ink-muted">
                    Run Twitch polls, predictions, and channel point rewards, and update your Twitch
                    or Kick stream titles and categories without opening a browser.
                  </p>
                </div>
              </div>
            </div>
          </div>
        </div>
      </section>

      <!-- BOT INTEGRATIONS -->
      <section id="bots" class="border-b border-white/[0.08] py-20 lg:py-28">
        <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
          <div class="grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
            <div class="flex flex-col justify-between gap-6 lg:col-span-6">
              <UiSectionHeader
                title="Bot Integrations"
                description="Autocomplete live channel commands from Twir, JeetBot, Fossabot, Nightbot, PotatBotat, and Supibot directly inside the composer — no need to memorize prefixes or command names."
              />

              <div class="grid flex-1 grid-cols-1 gap-3 sm:grid-cols-2">
                <div
                  v-for="bot in BOT_INTEGRATIONS"
                  :key="bot.id"
                  class="flex items-start justify-between gap-3 rounded-2xl border border-white/[0.08] bg-surface p-4 transition hover:border-brand/40"
                >
                  <div class="min-w-0">
                    <div class="flex items-center gap-2">
                      <span :class="['h-2 w-2 shrink-0 rounded-full', bot.accentClass]" />
                      <span class="text-sm font-semibold text-white">{{ bot.name }}</span>
                    </div>
                    <p class="mt-1.5 text-xs leading-relaxed text-ink-muted">
                      {{ bot.description }}
                    </p>
                  </div>
                  <UiKbd class="shrink-0">{{ bot.prefix }}</UiKbd>
                </div>
              </div>
            </div>

            <!-- Real TwirChat Composer Autocomplete Popup Preview -->
            <div class="lg:col-span-6">
              <div
                class="flex h-full flex-col justify-between overflow-hidden rounded-2xl border border-[#2f2d39] bg-[#17161c] p-5 shadow-[0_24px_70px_-28px_rgba(0,0,0,0.9)] select-none"
              >
                <!-- Autocomplete Popover (#1f1e26) -->
                <div
                  class="flex flex-1 flex-col overflow-hidden rounded-xl border border-[#34323f] bg-[#1f1e26]"
                >
                  <div
                    class="flex items-center justify-between border-b border-white/[0.06] px-3.5 py-2.5 text-[11px] text-[#9896a8]"
                  >
                    <span>Bot commands · #pixelharbor</span>
                    <span class="font-mono text-[10px]">Tab to complete</span>
                  </div>

                  <div class="grid flex-1 grid-rows-6 divide-y divide-white/[0.045] text-xs">
                    <div
                      class="flex items-center justify-between gap-3 bg-[#a78bfa]/15 px-3.5 py-2.5"
                    >
                      <div class="flex min-w-0 items-center gap-2">
                        <span class="font-mono font-semibold text-white">!song</span>
                        <span class="truncate text-[#9896a8]">Show currently playing track</span>
                      </div>
                      <span
                        class="shrink-0 rounded-md border border-brand/40 bg-brand/15 px-2 py-0.5 font-mono text-[10px] font-medium text-brand-soft"
                      >
                        Twir
                      </span>
                    </div>

                    <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
                      <div class="flex min-w-0 items-center gap-2">
                        <span class="font-mono font-semibold text-[#ecebf1]">!so</span>
                        <span class="truncate text-[#9896a8]">Shoutout another streamer</span>
                      </div>
                      <span
                        class="shrink-0 rounded-md border border-brand-blue/35 bg-brand-blue/15 px-2 py-0.5 font-mono text-[10px] font-medium text-[#7cc0ff]"
                      >
                        JeetBot
                      </span>
                    </div>

                    <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
                      <div class="flex min-w-0 items-center gap-2">
                        <span class="font-mono font-semibold text-[#ecebf1]">!schedule</span>
                        <span class="truncate text-[#9896a8]">Upcoming stream times</span>
                      </div>
                      <span
                        class="shrink-0 rounded-md border border-twitch/35 bg-twitch/15 px-2 py-0.5 font-mono text-[10px] font-medium text-[#c9a8ff]"
                      >
                        Fossabot
                      </span>
                    </div>

                    <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
                      <div class="flex min-w-0 items-center gap-2">
                        <span class="font-mono font-semibold text-[#ecebf1]">!socials</span>
                        <span class="truncate text-[#9896a8]">Discord, YouTube &amp; links</span>
                      </div>
                      <span
                        class="shrink-0 rounded-md border border-white/15 bg-white/[0.06] px-2 py-0.5 font-mono text-[10px] font-medium text-ink-secondary"
                      >
                        Nightbot
                      </span>
                    </div>

                    <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
                      <div class="flex min-w-0 items-center gap-2">
                        <span class="font-mono font-semibold text-[#ecebf1]">#weather</span>
                        <span class="truncate text-[#9896a8]">Check local weather forecast</span>
                      </div>
                      <span
                        class="shrink-0 rounded-md border border-warning/35 bg-warning/15 px-2 py-0.5 font-mono text-[10px] font-medium text-[#fcd34d]"
                      >
                        PotatBotat
                      </span>
                    </div>

                    <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
                      <div class="flex min-w-0 items-center gap-2">
                        <span class="font-mono font-semibold text-[#ecebf1]">$ping</span>
                        <span class="truncate text-[#9896a8]">Check bot latency &amp; uptime</span>
                      </div>
                      <span
                        class="shrink-0 rounded-md border border-success/35 bg-success/15 px-2 py-0.5 font-mono text-[10px] font-medium text-[#59f3a6]"
                      >
                        Supibot
                      </span>
                    </div>
                  </div>
                </div>

                <!-- Composer Input underneath -->
                <div
                  class="mt-3 flex shrink-0 items-center gap-2 rounded-lg border border-[#a78bfa]/55 bg-[#121116] px-3 py-2"
                >
                  <span class="font-mono text-xs text-white">!s</span>
                  <span class="h-3.5 w-[1.5px] bg-[#a78bfa]" />
                  <span class="ml-auto font-mono text-[11px] text-[#9896a8]">6 bots active</span>
                </div>
              </div>
            </div>
          </div>
        </div>
      </section>

      <!-- THEMES & APPEARANCE -->
      <section id="themes" class="border-b border-white/[0.08] bg-surface/30 py-20 lg:py-28">
        <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
          <UiSectionHeader
            title="Appearance & Themes"
            description="Built-in presets or your own 5-color palette. Try Default Dark, Dusk, Catppuccin, Everforest, Gruvbox, and Daybreak — or switch to Custom and watch colors preview live as you type."
          />

          <div class="mt-10 grid grid-cols-1 items-stretch gap-6 lg:grid-cols-12">
            <div class="lg:col-span-8">
              <div
                class="aspect-[16/10] overflow-hidden rounded-2xl border border-white/[0.1] bg-[#0D0D12] p-2"
              >
                <ThemeLivePreview v-if="activeThemePreset" :preset="activeThemePreset" />
              </div>
            </div>

            <div class="grid grid-rows-6 gap-2.5 lg:col-span-4">
              <button
                v-for="preset in THEME_PRESETS"
                :key="preset.id"
                type="button"
                :class="[
                  'flex h-full w-full cursor-pointer items-center rounded-2xl border px-4 py-3 text-left transition-colors duration-150',
                  selectedThemeId === preset.id
                    ? 'border-brand bg-surface-elevated shadow-[0_0_0_1px_rgba(93,88,245,0.35)]'
                    : 'border-white/[0.08] bg-surface hover:border-white/[0.18] hover:bg-surface-elevated/70',
                ]"
                @click="selectTheme(preset.id)"
              >
                <div class="flex w-full items-center justify-between gap-3">
                  <div class="min-w-0">
                    <div class="text-sm font-semibold text-white">{{ preset.name }}</div>
                    <div class="truncate text-xs text-ink-muted">{{ preset.subtitle }}</div>
                  </div>
                  <div class="flex shrink-0 items-center gap-1">
                    <span
                      v-for="(hex, key) in preset.colors"
                      :key="key"
                      class="h-5 w-5 rounded-full border border-white/15"
                      :style="{ backgroundColor: hex }"
                      :title="`${key}: ${hex}`"
                    />
                  </div>
                </div>
              </button>
            </div>
          </div>
        </div>
      </section>

      <!-- DOWNLOAD SECTION -->
      <section id="download" class="twir-subtle-grid py-20 lg:py-28">
        <div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
          <UiSectionHeader
            title="Installation & Updates"
            description="Download TwirChat for your desktop. Free builds for Linux, Windows, and macOS with automatic in-app updates applied cleanly on restart."
            align="center"
          />

          <div class="mt-12 grid grid-cols-1 gap-5 lg:grid-cols-3">
            <UiCard
              v-for="target in DOWNLOAD_TARGETS"
              :key="target.id"
              variant="interactive"
              class="flex flex-col justify-between"
            >
              <div>
                <div class="flex items-center gap-3">
                  <span
                    class="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-white/[0.1] bg-surface-elevated text-ink-secondary"
                  >
                    <svg
                      v-if="target.id === 'windows'"
                      class="h-4 w-4"
                      viewBox="0 0 24 24"
                      fill="currentColor"
                    >
                      <path
                        d="M0 3.449L9.75 2.1v9.451H0m10.949-9.602L24 0v11.4H10.949M0 12.6h9.75v9.451L0 20.699M10.949 12.6H24V24l-12.9-1.801"
                      />
                    </svg>
                    <svg
                      v-else-if="target.id === 'macos'"
                      class="h-4 w-4"
                      viewBox="0 0 24 24"
                      fill="currentColor"
                    >
                      <path
                        d="M18.71 19.5c-.83 1.24-1.71 2.45-3.05 2.47-1.34.03-1.77-.79-3.29-.79-1.53 0-2 .77-3.27.82-1.31.05-2.3-1.32-3.14-2.53C4.25 17 2.94 12.45 4.7 9.39c.87-1.52 2.43-2.48 4.12-2.51 1.28-.02 2.5.87 3.29.87.78 0 2.26-1.07 3.81-.91.65.03 2.47.26 3.64 1.98-.09.06-2.17 1.28-2.15 3.81.03 3.02 2.65 4.03 2.68 4.04-.03.07-.42 1.44-1.38 2.83M15.96 6.32c.64-.78 1.08-1.86.96-2.94-.93.04-2.06.62-2.72 1.4-.58.68-1.1 1.79-.96 2.84 1.04.08 2.08-.52 2.72-1.3"
                      />
                    </svg>
                    <svg
                      v-else
                      class="h-4 w-4"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="2"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                    >
                      <polyline points="4 17 10 11 4 5" />
                      <line x1="12" y1="19" x2="20" y2="19" />
                    </svg>
                  </span>
                  <div>
                    <h3 class="text-base font-semibold text-white">{{ target.os }}</h3>
                    <p class="text-xs text-ink-muted">{{ target.packageName }}</p>
                  </div>
                </div>

                <ul class="mt-5 space-y-2 border-t border-white/[0.07] pt-4 text-xs text-ink-muted">
                  <li v-for="req in target.requirements" :key="req" class="flex items-center gap-2">
                    <span class="h-1 w-1 shrink-0 rounded-full bg-ink-subtle" />
                    <span>{{ req }}</span>
                  </li>
                </ul>
              </div>

              <div class="mt-6">
                <UiButton :href="RELEASES_URL" variant="primary" class="w-full">
                  <Download class="h-4 w-4" />
                  <span>{{ target.ctaLabel }}</span>
                </UiButton>
              </div>
            </UiCard>
          </div>
        </div>
      </section>
    </main>

    <SiteFooter />
  </div>
</template>
