import {
  AlertTriangle,
  Check,
  Clock,
  Copy,
  ExternalLink,
  EyeOff,
  Lock,
  PenLine,
  Plus,
  RefreshCw,
  SlidersHorizontal,
  Users,
} from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'

import { ChatRoleBadge } from '@/components/app/chat-role-badge/ChatRoleBadge'
import { ChatUserAvatar } from '@/components/app/chat-user-avatar/ChatUserAvatar'
import { usePreviewVisibility } from '@/hooks/app/usePreviewVisibility'
import {
  DesktopDot,
  DesktopIcon,
  DesktopPlatformIcon,
  DesktopThemeProvider,
  darkTheme,
  withAlpha,
} from '@/lib/gpuix-web'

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

export function UserCardPreview() {
  const rootRef = useRef<HTMLDivElement | null>(null)
  const targetRefs = useRef<Map<CursorTarget, HTMLElement>>(new Map())
  const isVisible = usePreviewVisibility(rootRef)

  const [activeTab, setActiveTab] = useState<UserCardTab>(UserCardTab.Profile)
  const [userInteracted, setUserInteracted] = useState(false)
  const userInteractedRef = useRef(userInteracted)
  userInteractedRef.current = userInteracted

  const [copiedId, setCopiedId] = useState(false)
  const [isFollowing, setIsFollowing] = useState(false)
  const [aliasSaved, setAliasSaved] = useState(false)
  const [isRefreshing, setIsRefreshing] = useState(false)

  const [cursorVisible, setCursorVisible] = useState(false)
  const [cursorX, setCursorX] = useState(240)
  const [cursorY, setCursorY] = useState(180)
  const [cursorClicking, setCursorClicking] = useState(false)
  const [rippleActive, setRippleActive] = useState(false)

  const runGenRef = useRef(0)
  const disposedRef = useRef(false)

  const setTargetRef = useCallback((key: CursorTarget, el: HTMLElement | null): void => {
    if (el) targetRefs.current.set(key, el)
    else targetRefs.current.delete(key)
  }, [])

  const triggerCopy = useCallback((): void => {
    setCopiedId(true)
    setTimeout(() => setCopiedId(false), 1100)
  }, [])

  const triggerAliasSave = useCallback((): void => {
    setAliasSaved(true)
    setTimeout(() => setAliasSaved(false), 1100)
  }, [])

  const triggerRefresh = useCallback((): void => {
    setIsRefreshing(true)
    setTimeout(() => setIsRefreshing(false), 750)
  }, [])

  const stopLoop = useCallback((): void => {
    runGenRef.current += 1
    setCursorVisible(false)
    setCursorClicking(false)
    setRippleActive(false)
  }, [])

  useEffect(() => {
    disposedRef.current = false
    return () => {
      disposedRef.current = true
      stopLoop()
    }
  }, [stopLoop])

  useEffect(() => {
    if (!isVisible || userInteracted) {
      stopLoop()
      return
    }

    const gen = ++runGenRef.current

    const isRunning = (): boolean =>
      !disposedRef.current && !userInteractedRef.current && gen === runGenRef.current

    const waitMs = (ms: number): Promise<boolean> =>
      new Promise((resolve) => {
        setTimeout(() => resolve(isRunning()), ms)
      })

    const moveCursorTo = (key: CursorTarget): boolean => {
      const root = rootRef.current
      const el = targetRefs.current.get(key)
      if (!root || !el) return false
      const rootRect = root.getBoundingClientRect()
      const rect = el.getBoundingClientRect()
      setCursorX(rect.left - rootRect.left + rect.width * 0.55)
      setCursorY(rect.top - rootRect.top + rect.height * 0.55)
      return true
    }

    const clickTarget = async (key: CursorTarget, action: () => void): Promise<boolean> => {
      if (!(await waitMs(50))) return false
      if (!moveCursorTo(key)) return waitMs(400)
      if (!(await waitMs(560))) return false
      setCursorClicking(true)
      setRippleActive(true)
      action()
      if (!(await waitMs(220))) return false
      setCursorClicking(false)
      if (!(await waitMs(240))) return false
      setRippleActive(false)
      return waitMs(700)
    }

    const runDemoCycle = async (): Promise<boolean> => {
      if (!(await clickTarget('tab-moderation', () => setActiveTab(UserCardTab.Moderation))))
        return false
      if (!(await clickTarget('btn-copy-id', triggerCopy))) return false
      if (!(await clickTarget('btn-follow', () => setIsFollowing((prev) => !prev)))) return false
      if (!(await clickTarget('tab-notes', () => setActiveTab(UserCardTab.Notes)))) return false
      if (!(await clickTarget('btn-save-alias', triggerAliasSave))) return false
      if (!(await clickTarget('tab-history', () => setActiveTab(UserCardTab.History)))) return false
      if (!(await clickTarget('btn-refresh', triggerRefresh))) return false
      return clickTarget('tab-profile', () => setActiveTab(UserCardTab.Profile))
    }

    const runDemoLoop = async (): Promise<void> => {
      if (!(await waitMs(650))) return
      setCursorVisible(true)
      while (isRunning()) {
        if (!(await runDemoCycle())) return
      }
    }

    runDemoLoop().catch(() => undefined)
    return stopLoop
  }, [isVisible, userInteracted, stopLoop, triggerCopy, triggerAliasSave, triggerRefresh])

  return (
    <DesktopThemeProvider theme={darkTheme}>
      <div
        ref={rootRef}
        className="relative flex h-full min-h-[520px] flex-col overflow-hidden rounded-2xl border shadow-[0_30px_90px_-24px_rgba(0,0,0,0.95),0_0_70px_-12px_rgba(139,92,246,0.32)] select-none [overflow-anchor:none]"
        style={{
          borderColor: darkTheme.border,
          backgroundColor: darkTheme.bg,
          color: darkTheme.text,
        }}
      >
        <div
          className="flex h-10 shrink-0 items-center justify-between border-b px-2 opacity-60"
          style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.navBg }}
        >
          <div className="flex items-center gap-0.5">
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
                  3
                </span>
              </span>
              <span className="inline-flex h-7 w-7 items-center justify-center rounded-md">
                <DesktopIcon name="settings" size={16} color={darkTheme.text2} />
              </span>
            </div>
            <span className="mx-1 h-4 w-px shrink-0 bg-white/15" />
            <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md">
              <DesktopIcon name="search" size={14} color="#c8c5d6" />
            </span>
            <div className="mt-1.5 flex items-center gap-[5px] px-[9px] pt-[5px] pb-1 text-xs font-medium text-[#9896a8]">
              <DesktopIcon name="home" size={13} color={darkTheme.text2} />
              <span>My channels</span>
            </div>
            <div
              className="relative mt-1.5 flex items-center gap-[5px] rounded-t-[6px] border-b-2 px-[9px] pt-[5px] pb-1 text-xs font-medium"
              style={{
                borderColor: darkTheme.accent.primary,
                backgroundColor: darkTheme.accent.tint10,
                color: darkTheme.accent.primary,
              }}
            >
              <DesktopDot
                size={5}
                color={darkTheme.accent.primary}
                style={{ position: 'absolute', top: 3, left: 2 }}
              />
              <span>satont</span>
            </div>
            <span className="ml-1 inline-flex items-center justify-center">
              <DesktopIcon name="plus" size={14} color={darkTheme.text2} />
            </span>
          </div>
        </div>

        <div
          className="relative flex-1 overflow-hidden"
          style={{ backgroundColor: darkTheme.navBg }}
        >
          <div className="pointer-events-none flex flex-col opacity-25">
            {BG_MESSAGES.map((msg, idx) => (
              <div
                key={idx}
                className="flex items-start gap-2.5 border-t border-white/4 px-3 py-2.5 first:border-t-0"
              >
                <ChatUserAvatar
                  name={msg.author}
                  sizeClass="h-6 w-6"
                  fallbackBg={msg.bg}
                  fallbackText={msg.fg}
                />
                <div className="min-w-0">
                  <div className="text-[11px] font-semibold" style={{ color: msg.color }}>
                    {msg.author}
                  </div>
                  <div className="truncate text-[11px] text-[#c7c5d3]">{msg.text}</div>
                </div>
              </div>
            ))}
          </div>

          <div className="absolute inset-0 flex items-center justify-center bg-black/50 p-3">
            <div
              className="flex w-full max-w-[540px] flex-col overflow-hidden rounded-2xl border shadow-[0_24px_60px_-16px_rgba(0,0,0,0.95)]"
              style={{ borderColor: darkTheme.dialogBorder, backgroundColor: darkTheme.dialog }}
            >
              <div
                className="relative m-3 mb-2.5 flex items-start justify-between gap-3 overflow-hidden rounded-xl border border-white/12 px-4 py-3.5"
                style={{
                  background:
                    'linear-gradient(135deg, rgba(109, 69, 194, 0.72) 0%, rgba(72, 41, 134, 0.58) 55%, rgba(43, 30, 74, 0.78) 100%)',
                }}
              >
                <span className="pointer-events-none absolute -top-6 -left-4 h-36 w-36 rounded-full bg-white/[0.06]" />
                <span className="pointer-events-none absolute -top-10 right-16 h-44 w-44 rounded-full bg-white/[0.06]" />

                <div className="relative z-10 flex items-center gap-3.5">
                  <ChatUserAvatar
                    name="infybtw"
                    sizeClass="h-14 w-14 border-2 border-white/50 shadow-md"
                  />
                  <div className="flex flex-col items-start gap-1">
                    <div className="inline-flex items-center gap-1.5 rounded-lg bg-black/45 px-2.5 py-0.5 backdrop-blur-xs">
                      <span className="text-sm font-bold text-white">Infybtw</span>
                      <ChatRoleBadge role="mod" />
                      <ChatRoleBadge role="vip" />
                    </div>
                    <span className="inline-flex rounded-full bg-black/45 px-2.5 py-0.5 text-[11px] font-medium text-[#d6d4e0]">
                      @infybtw
                    </span>
                    <span className="inline-flex items-center gap-1 rounded-full bg-[#9146ff] px-2 py-0.5 text-[9px] font-bold tracking-wider text-white">
                      <DesktopPlatformIcon platform="twitch" size={10} color="#ffffff" />
                      <span>TWITCH</span>
                    </span>
                  </div>
                </div>

                <span className="relative z-10 inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-white/10 bg-black/75 px-3 py-1.5 text-[11px] font-medium text-white">
                  <ExternalLink className="h-3 w-3" />
                  <span>Open channel</span>
                </span>
              </div>

              <div className="px-3">
                <div className="flex items-center gap-1 rounded-xl border border-white/8 bg-[#15141b] p-1">
                  {TABS.map((tab) => (
                    <button
                      key={tab.id}
                      ref={(el) => setTargetRef(`tab-${tab.id}`, el)}
                      type="button"
                      className={`flex flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-lg px-2 py-1.5 text-[11px] whitespace-nowrap transition-all ${
                        activeTab === tab.id
                          ? 'bg-[#a78bfa] font-semibold text-[#141319] shadow-sm'
                          : 'font-medium text-[#9896a8] hover:bg-white/5 hover:text-[#ecebf1]'
                      }`}
                      onClick={() => {
                        setActiveTab(tab.id)
                        setUserInteracted(true)
                      }}
                    >
                      {tab.id === UserCardTab.Profile ? (
                        <Users className="h-3.5 w-3.5 shrink-0" />
                      ) : tab.id === UserCardTab.Moderation ? (
                        <SlidersHorizontal className="h-3.5 w-3.5 shrink-0" />
                      ) : tab.id === UserCardTab.Notes ? (
                        <PenLine className="h-3.5 w-3.5 shrink-0" />
                      ) : (
                        <Clock className="h-3.5 w-3.5 shrink-0" />
                      )}
                      <span className="truncate">{tab.label}</span>
                    </button>
                  ))}
                </div>
              </div>

              <div className="relative h-[244px] overflow-hidden p-3">
                {activeTab === UserCardTab.Profile ? (
                  <div className="flex h-full flex-col justify-center rounded-xl border border-white/8 bg-[#1f1e27]/85 p-4 text-center">
                    <ChatUserAvatar
                      name="infybtw"
                      sizeClass="mx-auto h-16 w-16 border border-white/12 shadow-inner"
                      roundedClass="rounded-xl"
                    />
                    <div className="mt-2.5 text-sm font-semibold text-white">infybtw</div>
                    <div className="text-xs text-[#9896a8]">@infybtw</div>
                    <div className="mt-3.5 flex w-full items-center justify-center gap-1.5 rounded-lg border border-white/10 bg-white/[0.03] py-2 text-[11px] font-medium text-[#d6d4e0]">
                      <ExternalLink className="h-3 w-3 text-[#9896a8]" />
                      <span>Open full size</span>
                    </div>
                  </div>
                ) : activeTab === UserCardTab.Moderation ? (
                  <div className="flex h-full flex-col gap-2.5">
                    <div className="grid grid-cols-2 gap-2.5">
                      <div className="rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                        <div className="flex items-center gap-2">
                          <span className="flex h-6 w-6 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]">
                            <Users className="h-3.5 w-3.5" />
                          </span>
                          <span className="text-xs font-semibold text-white">Active</span>
                        </div>
                        <div className="mt-2.5 grid grid-cols-2 gap-1.5">
                          <button
                            ref={(el) => setTargetRef('btn-copy-id', el)}
                            type="button"
                            className={`inline-flex cursor-pointer items-center gap-1 rounded-md border px-2 py-1 text-[10px] transition ${
                              copiedId
                                ? 'border-[#34d399]/50 bg-[#34d399]/15 text-[#86efac]'
                                : 'border-white/8 bg-white/[0.03] text-[#d6d4e0]'
                            }`}
                            onClick={triggerCopy}
                          >
                            {copiedId ? (
                              <Check className="h-2.5 w-2.5 shrink-0" />
                            ) : (
                              <Copy className="h-2.5 w-2.5 shrink-0 text-[#9896a8]" />
                            )}
                            <span className="truncate">
                              {copiedId ? 'Copied!' : 'Copy user ID'}
                            </span>
                          </button>
                          <span className="inline-flex items-center gap-1 rounded-md border border-white/8 bg-white/[0.03] px-2 py-1 text-[10px] text-[#d6d4e0]">
                            <Copy className="h-2.5 w-2.5 shrink-0 text-[#9896a8]" />
                            <span className="truncate">Copy name</span>
                          </span>
                        </div>
                        <div className="mt-1.5 flex items-center gap-1.5 rounded-md border border-white/8 bg-white/[0.03] px-2 py-1 text-[10px] text-[#d6d4e0]">
                          <EyeOff className="h-2.5 w-2.5 shrink-0 text-[#9896a8]" />
                          <span>Ignore highlights</span>
                        </div>
                      </div>

                      <div className="rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                        <div className="flex items-center gap-2">
                          <span className="flex h-6 w-6 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]">
                            <Users className="h-3.5 w-3.5" />
                          </span>
                          <span className="text-xs font-semibold text-white">Users actions</span>
                        </div>
                        <div className="mt-2.5 grid grid-cols-2 gap-1.5">
                          <span className="inline-flex items-center gap-1 rounded-md border border-white/8 bg-white/[0.03] px-2 py-1 text-[10px] text-[#d6d4e0]">
                            <Lock className="h-2.5 w-2.5 shrink-0 text-[#9896a8]" />
                            <span>Block</span>
                          </span>
                          <button
                            ref={(el) => setTargetRef('btn-follow', el)}
                            type="button"
                            className={`inline-flex cursor-pointer items-center gap-1 rounded-md border px-2 py-1 text-[10px] transition ${
                              isFollowing
                                ? 'border-[#a78bfa]/60 bg-[#a78bfa]/18 text-[#e9d5ff]'
                                : 'border-white/8 bg-white/[0.03] text-[#d6d4e0]'
                            }`}
                            onClick={() => setIsFollowing((prev) => !prev)}
                          >
                            {isFollowing ? (
                              <Check className="h-2.5 w-2.5 shrink-0" />
                            ) : (
                              <Plus className="h-2.5 w-2.5 shrink-0 text-[#9896a8]" />
                            )}
                            <span>{isFollowing ? 'Following' : 'Follow'}</span>
                          </button>
                        </div>
                      </div>
                    </div>

                    <div className="flex-1 rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                      <div className="flex items-center gap-2">
                        <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]">
                          <AlertTriangle className="h-3.5 w-3.5" />
                        </span>
                        <div className="min-w-0">
                          <div className="text-xs font-semibold text-white">Warning</div>
                          <div className="truncate text-[10px] text-[#9896a8]">
                            Send a formal warning with the selected reason.
                          </div>
                        </div>
                      </div>
                      <div className="mt-2 text-[10px] text-[#9896a8]">Reason</div>
                      <div className="mt-1 rounded-md border border-white/8 bg-[#141319] px-2.5 py-1 text-[10px] text-[#7b788b]">
                        Select or enter warning reason...
                      </div>
                    </div>
                  </div>
                ) : activeTab === UserCardTab.Notes ? (
                  <div className="flex h-full flex-col gap-2.5">
                    <div className="rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                      <div className="flex items-center gap-2">
                        <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]">
                          <PenLine className="h-3.5 w-3.5" />
                        </span>
                        <div className="min-w-0">
                          <div className="text-xs font-semibold text-white">Display alias</div>
                          <div className="truncate text-[10px] text-[#9896a8]">
                            Replaces the displayed name in chat. Leave empty to remove alias.
                          </div>
                        </div>
                      </div>
                      <div className="mt-2.5 flex items-center gap-2">
                        <div className="flex-1 rounded-lg border border-white/10 bg-[#141319] px-2.5 py-1.5 text-[11px] text-[#ecebf1]">
                          infybtw
                        </div>
                        <button
                          ref={(el) => setTargetRef('btn-save-alias', el)}
                          type="button"
                          className={`inline-flex cursor-pointer items-center gap-1 rounded-lg px-3 py-1.5 text-[11px] font-semibold transition ${
                            aliasSaved
                              ? 'bg-[#34d399] text-[#052e16]'
                              : 'bg-[#a78bfa] text-[#141319]'
                          }`}
                          onClick={triggerAliasSave}
                        >
                          <Check className="h-3 w-3" />
                          <span>{aliasSaved ? 'Saved' : 'Save'}</span>
                        </button>
                      </div>
                    </div>

                    <div className="flex-1 rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                      <div className="flex items-center gap-2">
                        <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]">
                          <PenLine className="h-3.5 w-3.5" />
                        </span>
                        <div className="min-w-0">
                          <div className="text-xs font-semibold text-white">Make note</div>
                          <div className="truncate text-[10px] text-[#9896a8]">
                            Private notes saved on this device. Supports Markdown headings, lists
                            and quotes.
                          </div>
                        </div>
                      </div>
                      <div className="mt-2 rounded-lg border border-white/8 bg-[#141319] px-2.5 py-1.5 text-[11px] text-[#c7c5d3]">
                        Regular community builder — shares custom color palettes for night builds.
                      </div>
                    </div>
                  </div>
                ) : (
                  <div className="flex h-full flex-col gap-2 rounded-xl border border-white/8 bg-[#1f1e27]/85 p-3">
                    <div className="flex items-center gap-2">
                      <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[#a78bfa]/20 text-[#c4b5fd]">
                        <Clock className="h-3.5 w-3.5" />
                      </span>
                      <div className="min-w-0">
                        <div className="text-xs font-semibold text-white">Chat logs</div>
                        <div className="truncate text-[10px] text-[#9896a8]">
                          Messages from this user in Satont
                        </div>
                      </div>
                    </div>

                    <button
                      ref={(el) => setTargetRef('btn-refresh', el)}
                      type="button"
                      className="flex cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-white/10 bg-white/[0.03] py-1.5 text-[11px] font-medium text-[#d6d4e0] transition hover:border-white/20"
                      onClick={triggerRefresh}
                    >
                      <RefreshCw
                        className={`h-3 w-3 text-[#9896a8] ${isRefreshing ? 'animate-spin text-[#c4b5fd]' : ''}`}
                      />
                      <span>{isRefreshing ? 'Refreshing...' : 'Refresh'}</span>
                    </button>

                    <div className="flex flex-1 flex-col divide-y divide-white/5 overflow-hidden rounded-lg border border-white/8 bg-[#141319]">
                      {HISTORY_MESSAGES.map((item, idx) => (
                        <div
                          key={idx}
                          className="flex items-baseline gap-2 px-2.5 py-1.5 text-[11px]"
                        >
                          <span className="shrink-0 font-mono text-[10px] text-[#7b788b]">
                            {item.time}
                          </span>
                          <span className="truncate text-[#ecebf1]">{item.text}</span>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            </div>
          </div>
        </div>

        <div
          className="flex min-h-[38px] shrink-0 items-center gap-1.5 border-t px-1.5 py-1 text-[13px] opacity-50"
          style={{
            borderColor: darkTheme.border,
            backgroundColor: darkTheme.bg,
            color: withAlpha(darkTheme.text2, 0.6),
          }}
        >
          <div
            className="flex shrink-0 items-center border-r pr-[5px]"
            style={{ borderColor: darkTheme.border }}
          >
            <span
              className="inline-flex h-7 w-6 items-center justify-center rounded-[5px]"
              style={{ backgroundColor: withAlpha('#9146ff', 0.16) }}
            >
              <DesktopPlatformIcon platform="twitch" size={14} />
            </span>
          </div>
          <span className="flex-1 truncate">Send a message...</span>
          <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center">
            <DesktopIcon name="smile" size={16} color={darkTheme.text2} />
          </span>
          <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center opacity-45">
            <DesktopIcon name="send" size={15} color={darkTheme.text2} />
          </span>
        </div>

        {cursorVisible ? (
          <div
            className="pointer-events-none absolute top-0 left-0 z-30 transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)]"
            style={{ transform: `translate3d(${cursorX}px, ${cursorY}px, 0)` }}
          >
            {rippleActive ? (
              <span className="absolute -top-2.5 -left-2.5 h-6 w-6 animate-ping rounded-full bg-[#a78bfa]/45" />
            ) : null}
            <svg
              className={`h-5 w-5 drop-shadow-[0_2px_6px_rgba(0,0,0,0.85)] transition-transform duration-150 ${
                cursorClicking ? 'scale-90' : 'scale-100'
              }`}
              viewBox="0 0 24 24"
              fill="none"
            >
              <path
                d="M5 3L19 12.5L12.5 13.8L9.2 20.5L5 3Z"
                fill="#ffffff"
                stroke="#141319"
                strokeWidth={1.6}
                strokeLinejoin="round"
              />
            </svg>
          </div>
        ) : null}
      </div>
    </DesktopThemeProvider>
  )
}
