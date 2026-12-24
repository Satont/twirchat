import { AlertTriangle } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'

import {
  ChatRoleBadge,
  type ChatRoleBadgeKind,
} from '@/components/app/chat-role-badge/ChatRoleBadge'
import { ChatUserAvatar } from '@/components/app/chat-user-avatar/ChatUserAvatar'
import { usePreviewVisibility } from '@/hooks/app/usePreviewVisibility'
import { withBase } from '@/lib/base-url'
import {
  DesktopDot,
  DesktopIcon,
  DesktopPlatformIcon,
  DesktopThemeProvider,
  darkTheme,
  platformColor,
  semantic,
  withAlpha,
} from '@/lib/gpuix-web'

import { BASE_SECONDS, EMOTES, KICK_SCRIPT, MAX_VISIBLE, MY_CHANNELS_SCRIPT } from './consts'
import {
  ActiveTab,
  PlatformKind,
  type ChatFeedItem,
  type EmoteDef,
  type FeedTemplate,
  type MessagePart,
} from './types'

const MENTION_PATTERN = /(@[A-Za-z0-9_]+)/g

function formatClock(totalSeconds: number): string {
  const secs = totalSeconds % 86400
  const hh = String(Math.floor(secs / 3600)).padStart(2, '0')
  const mm = String(Math.floor((secs % 3600) / 60)).padStart(2, '0')
  const ss = String(secs % 60).padStart(2, '0')
  return `${hh}:${mm}:${ss}`
}

function parseTextWithMentions(text: string): MessagePart[] {
  return text
    .split(MENTION_PATTERN)
    .filter((segment) => segment.length > 0)
    .map((segment) =>
      segment.startsWith('@') ? { text: segment, kind: 'mention' } : { text: segment },
    )
}

function roleForAuthor(author: string): ChatRoleBadgeKind | null {
  if (author === 'Satont') return 'broadcaster'
  if (author === 'alexue4') return 'sub'
  if (author === 'infybtw') return 'mod'
  if (author === 'Lanxre') return 'vip'
  if (author === 'TwirApp' || author === 'TwirBot') return 'bot'
  return null
}

function emoteSrc(emote: EmoteDef): string {
  return withBase(`images/emotes/${emote.file}`)
}

function materializeTemplate(template: FeedTemplate, uid: number, time: string): ChatFeedItem {
  if (template.kind === 'automod') {
    return { ...template, uid, time, decision: 'pending' }
  }
  return { ...template, uid, time }
}

function seedFeed(script: FeedTemplate[], startUid: number, startSec: number): ChatFeedItem[] {
  return script
    .slice(0, 6)
    .map((tpl, idx) => materializeTemplate(tpl, startUid + idx, formatClock(startSec + idx * 4)))
}

export function HeroChatPreview() {
  const windowRef = useRef<HTMLDivElement | null>(null)
  const tabMyChannelsRef = useRef<HTMLButtonElement | null>(null)
  const tabKickRef = useRef<HTMLButtonElement | null>(null)
  const kickTargetBtnRef = useRef<HTMLButtonElement | null>(null)
  const twitchTargetBtnRef = useRef<HTMLButtonElement | null>(null)
  const smileBtnRef = useRef<HTMLButtonElement | null>(null)
  const emoteTileRefs = useRef<Record<string, HTMLDivElement | null>>({})

  const isVisible = usePreviewVisibility(windowRef)

  const [activeTab, setActiveTab] = useState<ActiveTab>(ActiveTab.MyChannels)
  const activeTabRef = useRef(activeTab)
  activeTabRef.current = activeTab

  const [myChannelsItems, setMyChannelsItems] = useState<ChatFeedItem[]>(() =>
    seedFeed(MY_CHANNELS_SCRIPT, 1, BASE_SECONDS),
  )
  const [kickItems, setKickItems] = useState<ChatFeedItem[]>(() =>
    seedFeed(KICK_SCRIPT, 50, BASE_SECONDS + 24),
  )

  const [paused, setPaused] = useState(false)
  const pausedRef = useRef(paused)
  pausedRef.current = paused

  const [sendToKick, setSendToKick] = useState(true)
  const sendToKickRef = useRef(sendToKick)
  sendToKickRef.current = sendToKick

  const [sendToTwitch, setSendToTwitch] = useState(true)
  const sendToTwitchRef = useRef(sendToTwitch)
  sendToTwitchRef.current = sendToTwitch

  const [composerText, setComposerText] = useState('')
  const composerTextRef = useRef(composerText)
  composerTextRef.current = composerText

  const [composerEmote, setComposerEmote] = useState<EmoteDef | null>(null)
  const composerEmoteRef = useRef(composerEmote)
  composerEmoteRef.current = composerEmote

  const [emotePickerOpen, setEmotePickerOpen] = useState(false)
  const [hoveredEmoteId, setHoveredEmoteId] = useState<string | null>(null)
  const [cursorVisible, setCursorVisible] = useState(false)
  const [cursorX, setCursorX] = useState(240)
  const [cursorY, setCursorY] = useState(240)
  const [cursorClicking, setCursorClicking] = useState(false)
  const [rippleActive, setRippleActive] = useState(false)

  const nextUidRef = useRef(100)
  const clockSecRef = useRef(BASE_SECONDS + 48)
  const myChannelsCursorRef = useRef(6)
  const kickCursorRef = useRef(6)
  const runGenRef = useRef(0)
  const disposedRef = useRef(false)

  const materialize = useCallback((template: FeedTemplate, timeOverride?: string): ChatFeedItem => {
    const uid = nextUidRef.current++
    const time = timeOverride ?? formatClock(clockSecRef.current)
    if (!timeOverride) clockSecRef.current += 4
    return materializeTemplate(template, uid, time)
  }, [])

  const appendToTab = useCallback((tab: ActiveTab, item: ChatFeedItem): void => {
    const updater = (prev: ChatFeedItem[]): ChatFeedItem[] => {
      const updated = [...prev, item]
      return updated.length > MAX_VISIBLE ? updated.slice(updated.length - MAX_VISIBLE) : updated
    }
    if (tab === ActiveTab.MyChannels) setMyChannelsItems(updater)
    else setKickItems(updater)
  }, [])

  const togglePlatformTarget = useCallback(
    (platform: PlatformKind.Kick | PlatformKind.Twitch): void => {
      if (platform === PlatformKind.Kick) {
        if (sendToKickRef.current && !sendToTwitchRef.current) return
        const next = !sendToKickRef.current
        sendToKickRef.current = next
        setSendToKick(next)
      } else {
        if (sendToTwitchRef.current && !sendToKickRef.current) return
        const next = !sendToTwitchRef.current
        sendToTwitchRef.current = next
        setSendToTwitch(next)
      }
    },
    [],
  )

  const selectTabManual = useCallback((tab: ActiveTab): void => {
    runGenRef.current += 1
    setEmotePickerOpen(false)
    setHoveredEmoteId(null)
    setCursorVisible(false)
    setComposerText('')
    setComposerEmote(null)
    setActiveTab(tab)
  }, [])

  const decideAutoMod = useCallback((uid: number, decision: 'allowed' | 'denied'): void => {
    setMyChannelsItems((prev) =>
      prev.map((entry) =>
        entry.uid === uid && entry.kind === 'automod' ? { ...entry, decision } : entry,
      ),
    )
  }, [])

  useEffect(() => {
    disposedRef.current = false
    return () => {
      disposedRef.current = true
      runGenRef.current += 1
    }
  }, [])

  useEffect(() => {
    if (!isVisible) {
      runGenRef.current += 1
      setEmotePickerOpen(false)
      setHoveredEmoteId(null)
      setCursorVisible(false)
      setCursorClicking(false)
      setRippleActive(false)
      setComposerText('')
      setComposerEmote(null)
      return
    }

    const gen = ++runGenRef.current
    const isRunning = (): boolean => !disposedRef.current && gen === runGenRef.current

    const feedTimerId = setInterval(() => {
      if (pausedRef.current) return
      const tab = activeTabRef.current
      const tpl =
        tab === ActiveTab.MyChannels
          ? MY_CHANNELS_SCRIPT[myChannelsCursorRef.current++ % MY_CHANNELS_SCRIPT.length]
          : KICK_SCRIPT[kickCursorRef.current++ % KICK_SCRIPT.length]
      if (tpl) appendToTab(tab, materialize(tpl))
    }, 2500)

    const waitMs = (ms: number): Promise<boolean> =>
      new Promise((resolve) => {
        const start = Date.now()
        const check = (): void => {
          if (!isRunning()) {
            resolve(false)
            return
          }
          if (pausedRef.current) {
            setTimeout(check, 180)
            return
          }
          const elapsed = Date.now() - start
          if (elapsed >= ms) {
            resolve(true)
            return
          }
          setTimeout(check, Math.min(80, ms - elapsed))
        }
        setTimeout(check, Math.min(80, ms))
      })

    const moveCursorTo = (el: HTMLElement | null): void => {
      const container = windowRef.current
      if (!container || !el) return
      const cRect = container.getBoundingClientRect()
      const eRect = el.getBoundingClientRect()
      setCursorX(Math.round(eRect.left - cRect.left + eRect.width * 0.55))
      setCursorY(Math.round(eRect.top - cRect.top + eRect.height * 0.55))
      setCursorVisible(true)
    }

    const clickCursor = async (): Promise<boolean> => {
      setCursorClicking(true)
      setRippleActive(true)
      if (!(await waitMs(140))) return false
      setCursorClicking(false)
      if (!(await waitMs(220))) return false
      setRippleActive(false)
      return true
    }

    const typeLine = async (text: string): Promise<boolean> => {
      composerTextRef.current = ''
      setComposerText('')
      const chars = Array.from(text)
      for (let i = 0; i < chars.length; i += 1) {
        if (!isRunning()) return false
        const next = chars.slice(0, i + 1).join('')
        composerTextRef.current = next
        setComposerText(next)
        const ch = chars[i] ?? ''
        const delay = ch === ' ' ? 68 : ch === '.' || ch === '!' ? 110 : 44
        if (!(await waitMs(delay))) return false
      }
      return true
    }

    const toggleTargetWithCursor = async (
      platform: PlatformKind.Kick | PlatformKind.Twitch,
    ): Promise<boolean> => {
      const targetEl =
        platform === PlatformKind.Kick ? kickTargetBtnRef.current : twitchTargetBtnRef.current
      moveCursorTo(targetEl)
      if (!(await waitMs(650))) return false
      if (!(await clickCursor())) return false
      togglePlatformTarget(platform)
      if (!(await waitMs(420))) return false
      setCursorVisible(false)
      return true
    }

    const pickEmoteWithCursor = async (emoteId: string): Promise<boolean> => {
      const emote = EMOTES.find((item) => item.id === emoteId)
      if (!emote) return true

      moveCursorTo(smileBtnRef.current)
      if (!(await waitMs(650))) return false
      if (!(await clickCursor())) return false

      setEmotePickerOpen(true)
      if (!(await waitMs(280))) return false

      const tile = emoteTileRefs.current[emote.id] ?? null
      moveCursorTo(tile)
      if (!(await waitMs(560))) return false
      setHoveredEmoteId(emote.id)
      if (!(await waitMs(200))) return false
      if (!(await clickCursor())) return false

      composerEmoteRef.current = emote
      setComposerEmote(emote)
      setHoveredEmoteId(null)
      setEmotePickerOpen(false)
      if (!(await waitMs(260))) return false
      setCursorVisible(false)
      return true
    }

    const switchTabWithCursor = async (targetTab: ActiveTab): Promise<boolean> => {
      const targetEl = targetTab === ActiveTab.Kick ? tabKickRef.current : tabMyChannelsRef.current
      moveCursorTo(targetEl)
      if (!(await waitMs(680))) return false
      if (!(await clickCursor())) return false
      activeTabRef.current = targetTab
      setActiveTab(targetTab)
      if (!(await waitMs(380))) return false
      setCursorVisible(false)
      return true
    }

    const sendComposer = async (tab: ActiveTab): Promise<boolean> => {
      const text = composerTextRef.current
      const emote = composerEmoteRef.current
      const parts: MessagePart[] = text ? parseTextWithMentions(emote ? `${text} ` : text) : []
      if (emote) parts.push({ text: emote.name, kind: 'emote', emote })
      if (parts.length === 0) return true

      const sentTime = formatClock(clockSecRef.current)
      clockSecRef.current += 4

      const targets: Array<PlatformKind.Kick | PlatformKind.Twitch> = []
      if (tab === ActiveTab.Kick) {
        targets.push(PlatformKind.Kick)
      } else {
        if (sendToTwitchRef.current) targets.push(PlatformKind.Twitch)
        if (sendToKickRef.current) targets.push(PlatformKind.Kick)
      }
      const finalTargets: Array<PlatformKind.Kick | PlatformKind.Twitch> =
        targets.length > 0 ? targets : [PlatformKind.Twitch]

      for (const platform of finalTargets) {
        const isKick = platform === PlatformKind.Kick
        appendToTab(
          tab,
          materialize(
            {
              kind: 'message',
              platform,
              initial: 'S',
              avatarBg: isKick ? '#bae6fd' : '#99f6e4',
              avatarText: isKick ? '#0c4a6e' : '#134e4a',
              author: 'Satont',
              authorColor: isKick ? '#7dd3fc' : '#5eead4',
              parts,
            },
            sentTime,
          ),
        )
      }

      composerTextRef.current = ''
      composerEmoteRef.current = null
      setComposerText('')
      setComposerEmote(null)
      return waitMs(280)
    }

    const cycles: Array<{
      tab: ActiveTab
      text: string
      emoteId: string | null
      targets?: { kick: boolean; twitch: boolean }
    }> = [
      {
        tab: ActiveTab.MyChannels,
        text: 'Shipping the new update tonight!',
        emoteId: 'catwow',
        targets: { kick: true, twitch: true },
      },
      {
        tab: ActiveTab.MyChannels,
        text: 'Thanks for the tip @Lanxre — awesome!',
        emoteId: 'peeposhake',
        targets: { kick: false, twitch: true },
      },
      {
        tab: ActiveTab.Kick,
        text: 'Jumping into Kick — live chat is synced!',
        emoteId: null,
      },
      {
        tab: ActiveTab.Kick,
        text: 'Zero frame drops on Kick, lets gooo',
        emoteId: 'popcat',
      },
    ]

    const runDemoLoop = async (): Promise<void> => {
      if (!(await waitMs(1200))) return
      let index = 0
      while (isRunning()) {
        const step = cycles[index % cycles.length]
        index += 1
        if (!step) return

        if (activeTabRef.current !== step.tab) {
          if (!(await switchTabWithCursor(step.tab))) return
          if (!(await waitMs(600))) return
        }

        if (step.targets) {
          if (sendToKickRef.current !== step.targets.kick) {
            if (!(await toggleTargetWithCursor(PlatformKind.Kick))) return
            if (!(await waitMs(320))) return
          }
          if (sendToTwitchRef.current !== step.targets.twitch) {
            if (!(await toggleTargetWithCursor(PlatformKind.Twitch))) return
            if (!(await waitMs(320))) return
          }
        }

        if (!(await typeLine(step.text))) return
        if (step.emoteId) {
          if (!(await pickEmoteWithCursor(step.emoteId))) return
        } else if (!(await waitMs(320))) {
          return
        }

        if (!(await sendComposer(step.tab))) return
        if (!(await waitMs(2200))) return
      }
    }

    runDemoLoop().catch(() => undefined)

    return () => {
      runGenRef.current += 1
      clearInterval(feedTimerId)
    }
  }, [isVisible, appendToTab, materialize, togglePlatformTarget])

  const visibleItems = activeTab === ActiveTab.MyChannels ? myChannelsItems : kickItems

  return (
    <DesktopThemeProvider theme={darkTheme}>
      <div
        className="relative mx-auto w-full max-w-[460px] select-none lg:mr-0 lg:ml-auto"
        aria-label="TwirChat desktop single-pane preview"
        onMouseEnter={() => setPaused(true)}
        onMouseLeave={() => setPaused(false)}
      >
        <div className="pointer-events-none absolute -inset-4 -z-10 rounded-3xl bg-gradient-to-b from-brand/25 via-brand-blue/10 to-transparent blur-2xl" />
        <div
          ref={windowRef}
          className="relative overflow-hidden rounded-xl border shadow-[0_30px_90px_-24px_rgba(0,0,0,0.95),0_0_70px_-12px_rgba(139,92,246,0.32)] [overflow-anchor:none]"
          style={{
            borderColor: darkTheme.border,
            backgroundColor: darkTheme.bg,
            color: darkTheme.text,
          }}
        >
          <div
            className="demo-cursor pointer-events-none absolute top-0 left-0 z-30"
            style={{
              transform: `translate3d(${cursorX}px, ${cursorY}px, 0)`,
              opacity: cursorVisible ? 1 : 0,
            }}
            aria-hidden="true"
          >
            {rippleActive ? (
              <span
                className={`cursor-ripple absolute -top-2.5 -left-2.5 h-6 w-6 rounded-full border-2 ${
                  activeTab === ActiveTab.Kick ? 'border-[#53fc18]' : 'border-[#a78bfa]'
                }`}
              />
            ) : null}
            <svg
              className={`h-5 w-5 drop-shadow-[0_3px_6px_rgba(0,0,0,0.75)] transition-transform duration-100 ${
                cursorClicking ? 'scale-90' : 'scale-100'
              }`}
              viewBox="0 0 24 24"
              fill="none"
            >
              <path
                d="M4.5 2.5L19.5 11.2L12.6 13.1L9.6 19.8L4.5 2.5Z"
                fill="#111116"
                stroke="#FFFFFF"
                strokeWidth={1.7}
                strokeLinejoin="round"
              />
            </svg>
          </div>

          <div
            className="flex h-10 items-center justify-between border-b px-2"
            style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.navBg }}
          >
            <div className="flex min-w-0 items-center gap-0.5">
              <div className="flex items-center gap-0.5 pr-1">
                <span
                  className="inline-flex h-7 w-7 items-center justify-center rounded-md"
                  style={{ backgroundColor: darkTheme.accent.tint15 }}
                >
                  <DesktopIcon name="chat" size={16} color={darkTheme.accent.primary} />
                </span>
                <span className="relative inline-flex h-7 w-7 items-center justify-center rounded-md">
                  <DesktopIcon name="globe" size={16} color={darkTheme.text2} />
                  <span
                    className="absolute -top-0.5 -right-0.5 inline-flex h-[13px] min-w-3 items-center justify-center rounded-[7px] border px-0.5 text-[9px] leading-[11px] font-bold"
                    style={{
                      borderColor: darkTheme.navBg,
                      backgroundColor: darkTheme.surface2,
                      color: darkTheme.successText,
                    }}
                  >
                    4
                  </span>
                </span>
                <span className="hidden h-7 w-7 items-center justify-center rounded-md sm:inline-flex">
                  <DesktopIcon name="settings" size={16} color={darkTheme.text2} />
                </span>
              </div>
              <span className="mx-1 h-4 w-px shrink-0 bg-white/15" />
              <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md">
                <DesktopIcon name="search" size={14} color="#c8c5d6" />
              </span>
              <button
                ref={tabMyChannelsRef}
                type="button"
                className={`mt-1.5 flex cursor-pointer items-center gap-[5px] rounded-t-[6px] border-b-2 px-[9px] pt-[5px] pb-1 text-xs font-medium transition-colors ${
                  activeTab === ActiveTab.MyChannels
                    ? 'border-[#a78bfa] bg-[#a78bfa]/10 text-[#a78bfa]'
                    : 'border-transparent text-[#9896a8] hover:bg-white/[0.09] hover:text-[#ecebf1]'
                }`}
                onClick={() => selectTabManual(ActiveTab.MyChannels)}
              >
                <DesktopIcon
                  name="home"
                  size={13}
                  color={
                    activeTab === ActiveTab.MyChannels ? darkTheme.accent.primary : darkTheme.text2
                  }
                />
                <span className="truncate">My channels</span>
              </button>
              <button
                ref={tabKickRef}
                type="button"
                className={`relative mt-1.5 flex cursor-pointer items-center gap-[5px] rounded-t-[6px] border-b-2 px-[9px] pt-[5px] pb-1 text-xs font-medium transition-colors ${
                  activeTab === ActiveTab.Kick
                    ? 'border-[#53fc18] bg-[#53fc18]/10 text-[#53fc18]'
                    : 'border-transparent text-[#9896a8] hover:bg-white/[0.09] hover:text-[#ecebf1]'
                }`}
                onClick={() => selectTabManual(ActiveTab.Kick)}
              >
                <DesktopDot
                  size={5}
                  color="#53fc18"
                  style={{ position: 'absolute', top: 3, left: 2 }}
                />
                <span className="truncate">satont</span>
              </button>
              <span className="inline-flex h-7 w-6 items-center justify-center">
                <DesktopIcon name="plus" size={14} color="rgba(255,255,255,0.45)" />
              </span>
            </div>
          </div>

          <div
            className="flex min-h-[34px] shrink-0 items-center justify-between gap-2 border-b py-1 pr-2 pl-2.5"
            style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.bg }}
          >
            {activeTab === ActiveTab.MyChannels ? (
              <div className="flex min-w-0 items-center gap-1.5 text-[11px]">
                <span className="truncate text-[#9896a8]">Satont</span>
                <span className="text-[#9896a8]/60">·</span>
                <DesktopDot size={7} color={semantic.success} />
                <span className="font-semibold" style={{ color: semantic.success }}>
                  128
                </span>
                <span className="text-[#9896a8]">watching</span>
              </div>
            ) : (
              <div className="flex min-w-0 items-center gap-1.5 text-[11px]">
                <DesktopDot size={7} color={semantic.success} />
                <span className="text-[#9896a8]/60">·</span>
                <span className="font-semibold" style={{ color: semantic.success }}>
                  386
                </span>
                <span className="text-[#9896a8]/60">·</span>
                <span className="truncate text-[#9896a8]">Just Chatting</span>
              </div>
            )}

            <div className="flex shrink-0 items-center gap-2 text-[#9896a8]">
              {activeTab === ActiveTab.MyChannels ? (
                <DesktopIcon name="settings" size={13} color={darkTheme.text2} />
              ) : null}
              <button
                type="button"
                className="inline-flex cursor-pointer items-center justify-center transition hover:text-white"
                aria-label={paused ? 'Resume live chat' : 'Pause live chat'}
                onClick={() => setPaused((prev) => !prev)}
              >
                <DesktopIcon
                  name={paused ? 'play' : 'pause'}
                  size={14}
                  color={paused ? darkTheme.accent.primary : darkTheme.text2}
                />
              </button>
              <DesktopIcon name="bell" size={14} color={darkTheme.text2} />
              <DesktopIcon name="moreVertical" size={14} color={darkTheme.text2} />
            </div>
          </div>

          <div className="relative h-[420px] overflow-hidden">
            <div className="pointer-events-none absolute inset-x-0 top-0 z-10 h-6 bg-gradient-to-b from-[#17161c] to-transparent" />

            <div className="absolute inset-x-0 bottom-0 flex flex-col">
              {visibleItems.map((entry) => (
                <div
                  key={entry.uid}
                  className="shrink-0 border-t border-white/4.5 first:border-t-0"
                >
                  {entry.kind === 'announcement' ? (
                    <div className="border border-[#1e69ff]/65 bg-[#1e69ff]/20">
                      <div className="flex items-center gap-1.5 px-3 pt-1.5">
                        <DesktopPlatformIcon platform="twitch" size={12} color="#60a5fa" />
                        <span className="text-[12.5px] font-bold text-[#ecebf1]">Announcement</span>
                      </div>
                      <div className="flex items-start gap-2.5 px-3 py-2">
                        <ChatUserAvatar
                          name={entry.author}
                          sizeClass="mt-0.5 h-7 w-7"
                          fallbackBg={entry.avatarBg}
                          fallbackText={entry.avatarText}
                        />
                        <div className="min-w-0 flex-1">
                          <div className="flex items-baseline gap-1.5">
                            <span
                              className="text-[13px] font-semibold"
                              style={{ color: entry.authorColor }}
                            >
                              {entry.author}
                            </span>
                            <span className="text-[11px] text-[#9896a8]">{entry.time}</span>
                          </div>
                          <p className="mt-0.5 text-[13px] leading-[1.4] text-[#ecebf1]">
                            {entry.text}
                          </p>
                        </div>
                      </div>
                    </div>
                  ) : entry.kind === 'automod' ? (
                    <div className="bg-[#f59e0b]/7 px-3 py-2">
                      <div className="flex flex-wrap items-center justify-between gap-2 text-[12px]">
                        <div className="flex min-w-0 items-center gap-1.5">
                          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[#f59e0b]" />
                          <span className="font-semibold text-[#ecebf1]">AutoMod:</span>
                          <span className="truncate text-[#9896a8]">
                            {entry.decision === 'pending'
                              ? entry.reason
                              : entry.decision === 'allowed'
                                ? 'Allowed in chat.'
                                : 'Denied and removed.'}
                          </span>
                        </div>
                        {entry.decision === 'pending' ? (
                          <div className="flex shrink-0 items-center gap-1.5 text-[11.5px] font-bold text-[#a78bfa]">
                            <button
                              type="button"
                              className="cursor-pointer transition hover:opacity-80"
                              onClick={() => decideAutoMod(entry.uid, 'allowed')}
                            >
                              Allow
                            </button>
                            <span className="text-[#9896a8]">·</span>
                            <button
                              type="button"
                              className="cursor-pointer transition hover:opacity-80"
                              onClick={() => decideAutoMod(entry.uid, 'denied')}
                            >
                              Deny
                            </button>
                          </div>
                        ) : null}
                      </div>
                      <div
                        className={`mt-1.5 flex items-baseline gap-1.5 border-l-2 pl-2 text-[12.5px] ${
                          entry.decision === 'allowed'
                            ? 'border-[#22c55e]'
                            : entry.decision === 'denied'
                              ? 'border-[#ef4444]'
                              : 'border-[#f59e0b]'
                        }`}
                      >
                        <span className="text-[10.5px] text-[#9896a8]">{entry.time}</span>
                        <span className="text-[#ecebf1]">
                          {entry.author}: {entry.text}
                        </span>
                      </div>
                    </div>
                  ) : entry.kind === 'donation' ? (
                    <div className="flex items-start gap-2 bg-[#1c1b22] px-3 py-2">
                      <span className="mt-0.5 inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#191919]">
                        <svg
                          className="h-4 w-4 shrink-0"
                          viewBox="0 0 69 80"
                          fill="none"
                          xmlns="http://www.w3.org/2000/svg"
                          aria-label="DonationAlerts"
                        >
                          <defs>
                            <linearGradient
                              id={`da-grad-${entry.uid}`}
                              x1="87.2%"
                              y1="0%"
                              x2="12.8%"
                              y2="100%"
                            >
                              <stop stopColor="#F59C07" offset="0%" />
                              <stop stopColor="#F57507" offset="100%" />
                            </linearGradient>
                          </defs>
                          <path
                            fill={`url(#da-grad-${entry.uid})`}
                            fillRule="nonzero"
                            d="M34.8586103,46.5882227 L29.4383109,46.5882227 C29.1227896,46.5896404 28.8214241,46.4709816 28.6091788,46.2617625 C28.3969336,46.0525435 28.2937566,45.7724279 28.325313,45.4910942 L28.8039021,40.6038855 C28.8504221,40.0844231 29.3353656,39.684617 29.9168999,39.6862871 L35.3371993,39.6862871 C35.6527206,39.6848694 35.9540862,39.8035282 36.1663314,40.0127473 C36.3785767,40.2219663 36.4817536,40.5020819 36.4501972,40.7834156 L35.9716081,45.6706244 C35.9250881,46.1900867 35.4401446,46.5898928 34.8586103,46.5882227 Z M35.7273704,37.0196078 L30.2062624,37.0196078 C29.5964177,37.0196078 29.1020408,36.5436108 29.1020408,35.9564386 L30.6037822,19.445421 C30.6711655,18.9085577 31.1463683,18.5059261 31.7080038,18.5098321 L37.2291117,18.5098321 C37.8389565,18.5098321 38.3333333,18.9858292 38.3333333,19.5730013 L36.7874231,36.0946506 C36.71732,36.6114677 36.2684318,37.0031485 35.7273704,37.0196078 Z M68.1907868,17.7655375 C68.7783609,18.4477209 69.0654113,19.3359027 68.9874243,20.2304671 L66.8294442,44.7595227 C66.7602449,45.5618649 66.4022166,46.3125114 65.8210422,46.8737509 L48.1740082,63.9078173 C47.5440361,64.5136721 46.7011436,64.8515656 45.8244317,64.849701 L27.0379034,64.849701 L10.5001116,80 L11.780782,64.8396809 L3.37070981,64.8396809 C2.42614186,64.8404154 1.52467299,64.4469919 0.886144518,63.7553546 C0.247616048,63.0637173 -0.0692823639,62.1374374 0.0127313353,61.2024067 L5.14549723,3.00601995 C5.32162283,1.29571214 6.77326374,-0.00377492304 8.50347571,8.23911697e-06 L51.3303063,8.23911697e-06 C52.3155567,-0.000274507348 53.2515294,0.428127083 53.8916472,1.17235281 L68.1907868,17.7655375 Z M55.1118136,40.0801644 L56.4832402,24.9398854 C56.5364472,24.0422509 56.2238954,23.1611024 55.6160145,22.4949959 L47.548799,13.2364798 C46.9095165,12.5050105 45.982605,12.084699 45.0076261,12.0841753 L19.5958971,12.0841753 C17.8656851,12.0803922 16.4140442,13.3798792 16.2379186,15.090187 L13.2127128,49.1583198 C13.1430685,50.0904539 13.4642119,51.0097453 14.1001037,51.6985265 C14.7359954,52.3873077 15.6300918,52.7843324 16.5706913,52.795594 L41.5588914,52.795594 C42.4258216,52.7976549 43.2601656,52.4674704 43.8882999,51.8737504 L54.1034116,42.2044127 C54.6867718,41.6406314 55.0449815,40.8860452 55.1118136,40.0801644 Z"
                          />
                        </svg>
                      </span>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-baseline justify-between gap-2">
                          <div className="flex items-baseline gap-1.5 text-[13px]">
                            <span className="font-bold text-[#ecebf1]">{entry.author}</span>
                            <span className="font-semibold text-[#f59e0b]">
                              donated {entry.amount}
                            </span>
                          </div>
                          <span className="text-[10.5px] text-[#9896a8]">
                            DonationAlerts · {entry.time}
                          </span>
                        </div>
                        <p className="mt-0.5 text-[12.5px] leading-[1.4] text-[#9896a8]">
                          {entry.message}
                        </p>
                      </div>
                    </div>
                  ) : (
                    <div
                      className={`flex items-start gap-2.5 px-3 py-2 ${
                        entry.firstMessage ? 'bg-[#f59e0b]/11' : ''
                      }`}
                      style={
                        activeTab === ActiveTab.MyChannels
                          ? { borderLeft: `2px solid ${platformColor(entry.platform)}` }
                          : undefined
                      }
                    >
                      <ChatUserAvatar
                        name={entry.author}
                        sizeClass="mt-0.5 h-7 w-7"
                        fallbackBg={entry.avatarBg}
                        fallbackText={entry.avatarText}
                      />

                      <div className="min-w-0 flex-1">
                        {entry.replyTo ? (
                          <div className="mb-0.5 flex items-center gap-1 truncate text-[11px] text-[#9896a8]">
                            <DesktopIcon name="reply" size={12} color={darkTheme.text2} />
                            <span className="font-medium text-[#ecebf1]/90">
                              {entry.replyTo.author}
                            </span>
                            <span className="truncate">: {entry.replyTo.text}</span>
                          </div>
                        ) : null}

                        <div className="flex flex-wrap items-center gap-1.5">
                          {roleForAuthor(entry.author) ? (
                            <ChatRoleBadge
                              role={roleForAuthor(entry.author) ?? 'sub'}
                              platform={entry.platform === PlatformKind.Kick ? 'kick' : 'twitch'}
                            />
                          ) : null}
                          <span
                            className="text-[13px] font-semibold"
                            style={{ color: entry.authorColor }}
                          >
                            {entry.author}
                          </span>
                          {entry.firstMessage ? (
                            <span className="rounded bg-[#f59e0b]/20 px-1.5 py-0.5 text-[10px] font-medium text-[#fbbf24]">
                              First message
                            </span>
                          ) : null}
                          <span className="text-[11px] text-[#9896a8]">{entry.time}</span>
                        </div>

                        <p className="mt-0.5 text-[13px] leading-[1.45] text-[#ecebf1]">
                          {entry.replyTo ? (
                            <span className="mr-1.5 inline-flex items-center gap-1 rounded-full border border-white/12 bg-white/[0.06] py-0 pr-2 pl-0.5 align-middle text-[12px] font-medium text-[#86efac]">
                              <ChatUserAvatar name={entry.replyTo.author} sizeClass="h-4 w-4" />
                              <span>@{entry.replyTo.author}</span>
                            </span>
                          ) : null}
                          {entry.parts.map((part, idx) =>
                            part.kind === 'mention' ? (
                              <span
                                key={idx}
                                className="inline-flex items-center gap-1 rounded-full border border-white/12 bg-white/[0.06] py-0 pr-2 pl-0.5 align-middle text-[12px] font-medium text-[#86efac]"
                              >
                                <ChatUserAvatar name={part.text} sizeClass="h-4 w-4" />
                                <span>{part.text}</span>
                              </span>
                            ) : part.kind === 'link' ? (
                              <span
                                key={idx}
                                className="text-[#a78bfa] underline underline-offset-2"
                              >
                                {part.text}
                              </span>
                            ) : part.kind === 'emote' && part.emote ? (
                              <img
                                key={idx}
                                src={emoteSrc(part.emote)}
                                alt={part.emote.name}
                                title={part.emote.name}
                                className="ml-1 inline-block h-6 w-auto align-middle object-contain"
                                draggable={false}
                              />
                            ) : (
                              <span key={idx}>{part.text}</span>
                            ),
                          )}
                        </p>
                      </div>
                    </div>
                  )}
                </div>
              ))}
            </div>

            {emotePickerOpen ? (
              <div
                className="absolute right-2.5 bottom-2 z-20 w-[290px] overflow-hidden rounded-[10px] border shadow-[0_8px_32px_#00000066]"
                style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.surface2 }}
              >
                <div
                  className="flex items-center gap-2 border-b px-3 py-2.5"
                  style={{ borderColor: darkTheme.border }}
                >
                  <DesktopIcon name="search" size={13} color={darkTheme.text2} />
                  <span className="h-3.5 w-[1.5px] bg-[#a78bfa]" />
                  <span className="text-[13px] text-[#9896a8]">Search emotes...</span>
                </div>

                <div className="flex">
                  <div
                    className="flex w-[50px] shrink-0 flex-col items-center gap-0.5 border-r p-2"
                    style={{ borderColor: darkTheme.border }}
                  >
                    <span
                      className="inline-flex h-8 w-[34px] items-center justify-center rounded-md"
                      style={{ backgroundColor: darkTheme.accent.tint15 }}
                      title="Global"
                    >
                      <DesktopIcon name="globe" size={16} color={darkTheme.accent.primary} />
                    </span>
                    <span
                      className="inline-flex h-8 w-[34px] items-center justify-center rounded-md font-mono text-[10px] font-bold text-[#d4d2df]"
                      title="7TV"
                    >
                      7v
                    </span>
                    <span
                      className="inline-flex h-8 w-[34px] items-center justify-center rounded-md font-mono text-[9px] font-bold text-[#9896a8]"
                      title="FFZ"
                    >
                      FFZ
                    </span>
                    <span
                      className="inline-flex h-8 w-[34px] items-center justify-center rounded-md font-mono text-[9px] font-bold text-[#ef4444]/80"
                      title="BTTV"
                    >
                      BT
                    </span>
                  </div>

                  <div className="flex-1 p-2.5">
                    <div className="mb-1.5 text-[10px] font-semibold tracking-wider text-[#9896a8]">
                      GLOBAL
                    </div>
                    <div className="grid grid-cols-4 gap-1.5">
                      {EMOTES.map((emote) => (
                        <div
                          key={emote.id}
                          ref={(el) => {
                            emoteTileRefs.current[emote.id] = el
                          }}
                          className={`flex h-11 items-center justify-center rounded-md p-1 transition ${
                            hoveredEmoteId === emote.id
                              ? 'scale-105 bg-[#a78bfa]/15'
                              : 'bg-[#a78bfa]/[0.06]'
                          }`}
                        >
                          <img
                            src={emoteSrc(emote)}
                            alt={emote.name}
                            title={emote.name}
                            className="h-8 w-8 object-contain"
                            draggable={false}
                          />
                        </div>
                      ))}
                    </div>
                  </div>
                </div>
              </div>
            ) : null}
          </div>

          <div
            className="flex min-h-[38px] shrink-0 items-center gap-1.5 border-t px-1.5 py-1 transition-colors duration-200"
            style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.bg }}
          >
            <div
              className="flex shrink-0 items-center gap-0.5 border-r pr-[5px]"
              style={{ borderColor: darkTheme.border }}
            >
              {activeTab === ActiveTab.Kick ? (
                <span
                  className="inline-flex h-7 w-6 items-center justify-center rounded-[5px]"
                  style={{ backgroundColor: withAlpha('#53fc18', 0.16) }}
                >
                  <DesktopPlatformIcon platform="kick" size={14} />
                </span>
              ) : (
                <>
                  <button
                    ref={kickTargetBtnRef}
                    type="button"
                    aria-pressed={sendToKick}
                    aria-label="Toggle Kick target"
                    className={`inline-flex h-7 w-6 cursor-pointer items-center justify-center rounded-[5px] transition ${
                      sendToKick
                        ? 'bg-[#53fc18]/[0.16]'
                        : 'bg-transparent opacity-55 hover:bg-white/5'
                    }`}
                    onClick={() => togglePlatformTarget(PlatformKind.Kick)}
                  >
                    <DesktopPlatformIcon
                      platform="kick"
                      size={14}
                      color={sendToKick ? '#53fc18' : 'rgba(152,150,168,0.4)'}
                    />
                  </button>
                  <button
                    ref={twitchTargetBtnRef}
                    type="button"
                    aria-pressed={sendToTwitch}
                    aria-label="Toggle Twitch target"
                    className={`inline-flex h-7 w-6 cursor-pointer items-center justify-center rounded-[5px] transition ${
                      sendToTwitch
                        ? 'bg-[#9146ff]/[0.16]'
                        : 'bg-transparent opacity-55 hover:bg-white/5'
                    }`}
                    onClick={() => togglePlatformTarget(PlatformKind.Twitch)}
                  >
                    <DesktopPlatformIcon
                      platform="twitch"
                      size={14}
                      color={sendToTwitch ? '#9146ff' : 'rgba(152,150,168,0.4)'}
                    />
                  </button>
                </>
              )}
            </div>

            <div className="flex min-w-0 flex-1 items-center gap-1.5 overflow-hidden text-[13px] whitespace-nowrap">
              {composerText || composerEmote ? (
                <>
                  {composerText ? (
                    <span className="truncate text-[#ecebf1]">{composerText}</span>
                  ) : null}
                  {composerEmote ? (
                    <img
                      src={emoteSrc(composerEmote)}
                      alt={composerEmote.name}
                      title={composerEmote.name}
                      className="h-5 w-auto shrink-0 object-contain"
                      draggable={false}
                    />
                  ) : null}
                  <span
                    className={`composer-caret inline-block h-3.5 w-[1.5px] shrink-0 ${
                      activeTab === ActiveTab.Kick ? 'bg-[#53fc18]' : 'bg-[#a78bfa]'
                    }`}
                  />
                </>
              ) : (
                <span className="text-[#9896a8]/60">Send a message...</span>
              )}
            </div>

            <button
              ref={smileBtnRef}
              type="button"
              className={`inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[5px] transition ${
                emotePickerOpen ? 'bg-[#a78bfa]/15' : ''
              }`}
              aria-label="Emote picker"
            >
              <DesktopIcon
                name="smile"
                size={16}
                color={emotePickerOpen ? darkTheme.accent.primary : darkTheme.text2}
              />
            </button>
            <span
              className={`inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition ${
                composerText || composerEmote ? '' : 'opacity-45'
              }`}
              aria-hidden="true"
            >
              <DesktopIcon
                name="send"
                size={15}
                color={composerText || composerEmote ? darkTheme.accent.primary : darkTheme.text2}
              />
            </span>
          </div>
        </div>
      </div>
    </DesktopThemeProvider>
  )
}
