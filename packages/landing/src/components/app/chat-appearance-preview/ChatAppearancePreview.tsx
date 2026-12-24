import {
  Check,
  ChevronDown,
  Clock,
  EyeOff,
  Globe,
  GripHorizontal,
  MessageSquare,
  Reply,
  Search,
  Settings,
  SlidersHorizontal,
  Type,
  Users,
} from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import { ChatRoleBadge } from '@/components/app/chat-role-badge/ChatRoleBadge'
import { ChatUserAvatar } from '@/components/app/chat-user-avatar/ChatUserAvatar'
import { usePreviewVisibility } from '@/hooks/app/usePreviewVisibility'
import {
  DesktopDot,
  DesktopIcon,
  DesktopSwitch,
  DesktopThemeProvider,
  darkTheme,
  semantic,
} from '@/lib/gpuix-web'

import { DEMO_SEQUENCE, DISPLAY_TOGGLES, HEADER_ACTION_CHIPS, SAMPLE_MESSAGES } from './consts'
import type { AppearanceLayoutMode, DemoTargetKey, DisplayToggleId, HeaderActionId } from './types'

function renderChipIcon(id: HeaderActionId, pinned: boolean) {
  if (pinned) return <Check className="h-2.5 w-2.5" />
  if (id === 'history') return <Clock className="h-2.5 w-2.5 text-[#9896a8]" />
  if (id === 'activities') return <Globe className="h-2.5 w-2.5 text-[#9896a8]" />
  if (id === 'whispers') return <Reply className="h-2.5 w-2.5 text-[#9896a8]" />
  if (id === 'filters') return <SlidersHorizontal className="h-2.5 w-2.5 text-[#9896a8]" />
  if (id === 'search') return <Search className="h-2.5 w-2.5 text-[#9896a8]" />
  if (id === 'chatters') return <Users className="h-2.5 w-2.5 text-[#9896a8]" />
  return <EyeOff className="h-2.5 w-2.5 text-[#9896a8]" />
}

export function ChatAppearancePreview() {
  const rootRef = useRef<HTMLDivElement | null>(null)
  const sliderTrackRef = useRef<HTMLDivElement | null>(null)
  const targetRefs = useRef<Map<DemoTargetKey, HTMLElement>>(new Map())
  const isVisible = usePreviewVisibility(rootRef)

  const [fontSize, setFontSize] = useState(13)
  const fontSizeRef = useRef(fontSize)
  fontSizeRef.current = fontSize

  const [layoutMode, setLayoutMode] = useState<AppearanceLayoutMode>('modern')
  const [pinnedActions, setPinnedActions] = useState<HeaderActionId[]>([])
  const [toggles, setToggles] = useState<Record<DisplayToggleId, boolean>>({
    colorStripe: true,
    avatars: true,
    badges: true,
    timestamp: true,
    borders: true,
  })

  const [userInteracted, setUserInteracted] = useState(false)
  const userInteractedRef = useRef(userInteracted)
  userInteractedRef.current = userInteracted

  const [cursorVisible, setCursorVisible] = useState(false)
  const [cursorX, setCursorX] = useState(240)
  const [cursorY, setCursorY] = useState(200)
  const [cursorClicking, setCursorClicking] = useState(false)
  const [cursorDragging, setCursorDragging] = useState(false)
  const [rippleActive, setRippleActive] = useState(false)

  const runGenRef = useRef(0)
  const disposedRef = useRef(false)

  const pinnedSet = useMemo(() => new Set(pinnedActions), [pinnedActions])
  const sliderPercent = ((fontSize - 11) / (22 - 11)) * 100

  const setTargetRef = useCallback((key: DemoTargetKey, el: HTMLElement | null): void => {
    if (el) targetRefs.current.set(key, el)
    else targetRefs.current.delete(key)
  }, [])

  const togglePin = useCallback((id: HeaderActionId, manual = false): void => {
    if (manual) setUserInteracted(true)
    setPinnedActions((prev) =>
      prev.includes(id) ? prev.filter((item) => item !== id) : [...prev, id],
    )
  }, [])

  const toggleDisplay = useCallback((id: DisplayToggleId, manual = false): void => {
    if (manual) setUserInteracted(true)
    setToggles((prev) => ({ ...prev, [id]: !prev[id] }))
  }, [])

  const setLayout = useCallback((mode: AppearanceLayoutMode, manual = false): void => {
    if (manual) setUserInteracted(true)
    setLayoutMode(mode)
  }, [])

  const setFont = useCallback((size: number, manual = false): void => {
    if (manual) setUserInteracted(true)
    setFontSize(size)
  }, [])

  const stopLoop = useCallback((): void => {
    runGenRef.current += 1
    setCursorVisible(false)
    setCursorClicking(false)
    setCursorDragging(false)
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

    const moveCursorTo = (key: DemoTargetKey): boolean => {
      const root = rootRef.current
      const el = targetRefs.current.get(key)
      if (!root || !el) return false
      const rootRect = root.getBoundingClientRect()
      const rect = el.getBoundingClientRect()
      setCursorX(rect.left - rootRect.left + rect.width * 0.5)
      setCursorY(rect.top - rootRect.top + rect.height * 0.5)
      return true
    }

    const positionCursorOnSlider = (size: number): boolean => {
      const root = rootRef.current
      const track = sliderTrackRef.current
      if (!root || !track) return false
      const rootRect = root.getBoundingClientRect()
      const trackRect = track.getBoundingClientRect()
      const pct = (size - 11) / (22 - 11)
      setCursorX(trackRect.left - rootRect.left + trackRect.width * pct)
      setCursorY(trackRect.top - rootRect.top + trackRect.height * 0.5)
      return true
    }

    const dragSliderTo = async (targetSize: number): Promise<boolean> => {
      if (!positionCursorOnSlider(fontSizeRef.current)) return waitMs(400)
      if (!(await waitMs(560))) return false
      setCursorClicking(true)
      setCursorDragging(true)
      const startSize = fontSizeRef.current
      const steps = 16
      for (let i = 1; i <= steps; i += 1) {
        const nextSize = startSize + ((targetSize - startSize) * i) / steps
        setFontSize(Math.round(nextSize * 10) / 10)
        positionCursorOnSlider(nextSize)
        if (!(await waitMs(28))) return false
      }
      setFontSize(targetSize)
      positionCursorOnSlider(targetSize)
      setCursorDragging(false)
      setCursorClicking(false)
      return waitMs(750)
    }

    const applyClickStep = (step: DemoTargetKey): void => {
      if (step === 'btn-filters') togglePin('filters')
      else if (step === 'btn-search') togglePin('search')
      else if (step === 'layout-compact') setLayout('compact')
      else if (step === 'layout-modern') setLayout('modern')
      else if (step === 'toggle-colorStripe') toggleDisplay('colorStripe')
      else if (step === 'toggle-avatars') toggleDisplay('avatars')
      else if (step === 'toggle-timestamp') toggleDisplay('timestamp')
      else if (step === 'toggle-borders') toggleDisplay('borders')
    }

    const runStep = async (step: DemoTargetKey): Promise<boolean> => {
      if (step === 'font-16') return dragSliderTo(16)
      if (step === 'font-14') return dragSliderTo(13)
      if (!moveCursorTo(step)) return waitMs(500)
      if (!(await waitMs(560))) return false
      setCursorClicking(true)
      setRippleActive(true)
      applyClickStep(step)
      if (!(await waitMs(220))) return false
      setCursorClicking(false)
      if (!(await waitMs(240))) return false
      setRippleActive(false)
      return waitMs(750)
    }

    const runDemoLoop = async (): Promise<void> => {
      if (!(await waitMs(700))) return
      setCursorVisible(true)
      let idx = 0
      while (isRunning()) {
        const step = DEMO_SEQUENCE[idx]
        idx = (idx + 1) % DEMO_SEQUENCE.length
        if (step && !(await runStep(step))) return
      }
    }

    runDemoLoop().catch(() => undefined)
    return stopLoop
  }, [isVisible, userInteracted, stopLoop, togglePin, toggleDisplay, setLayout])

  return (
    <DesktopThemeProvider theme={darkTheme}>
      <div
        ref={rootRef}
        className="relative flex h-full flex-col overflow-hidden rounded-2xl border shadow-[0_30px_90px_-24px_rgba(0,0,0,0.95),0_0_70px_-12px_rgba(139,92,246,0.32)] select-none [overflow-anchor:none]"
        style={{
          borderColor: darkTheme.dialogBorder,
          backgroundColor: darkTheme.dialog,
          color: darkTheme.text,
        }}
      >
        <div
          className="flex shrink-0 items-center justify-between border-b px-5 py-3.5"
          style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.dialog }}
        >
          <div>
            <div className="text-[16px] font-bold text-[#ecebf1]">Chat appearance</div>
            <div className="text-[11px] text-[#9896a8]">
              Preview updates as you change the options.
            </div>
          </div>
          <span className="inline-flex h-6 w-6 items-center justify-center rounded-md">
            <DesktopIcon name="close" size={14} color={darkTheme.text2} />
          </span>
        </div>

        <div
          className="mx-3.5 mt-3 shrink-0 overflow-hidden rounded-xl border"
          style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.bg }}
        >
          <div
            className="flex min-h-[30px] items-center justify-between border-b px-2.5 py-1 text-[11px]"
            style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.bg }}
          >
            <div className="flex items-center gap-1.5">
              <DesktopDot size={7} color={semantic.success} />
              <span className="text-[#9896a8]/60">·</span>
              <span className="font-semibold" style={{ color: semantic.success }}>
                1.3K
              </span>
              <span className="text-[#9896a8]/60">·</span>
              <span className="text-[#9896a8]">Satont</span>
            </div>
            <div className="flex items-center gap-1.5 text-[#9896a8]">
              {pinnedSet.has('history') ? <Clock className="h-3.5 w-3.5 text-[#c4b5fd]" /> : null}
              {pinnedSet.has('activities') ? (
                <Globe className="h-3.5 w-3.5 text-[#c4b5fd]" />
              ) : null}
              {pinnedSet.has('whispers') ? <Reply className="h-3.5 w-3.5 text-[#c4b5fd]" /> : null}
              {pinnedSet.has('filters') ? (
                <SlidersHorizontal className="h-3.5 w-3.5 text-[#c4b5fd]" />
              ) : null}
              {pinnedSet.has('search') ? <Search className="h-3.5 w-3.5 text-[#c4b5fd]" /> : null}
              {pinnedSet.has('chatters') ? <Users className="h-3.5 w-3.5 text-[#c4b5fd]" /> : null}
              <DesktopIcon name="pause" size={14} color={darkTheme.text2} />
              <DesktopIcon name="bell" size={14} color={darkTheme.text2} />
              <DesktopIcon name="moreVertical" size={14} color={darkTheme.text2} />
            </div>
          </div>

          <div className="flex h-[112px] flex-col justify-center overflow-hidden">
            {SAMPLE_MESSAGES.map((msg) => (
              <div
                key={msg.id}
                className={`transition-colors duration-200 ${
                  toggles.borders ? 'border-t border-white/[0.06] first:border-t-0' : ''
                } ${
                  layoutMode === 'compact'
                    ? 'flex items-center gap-1.5 px-2.5 py-1.5'
                    : 'flex items-start gap-2 px-2.5 py-2'
                }`}
                style={
                  toggles.colorStripe
                    ? { borderLeft: `2px solid ${msg.stripeColor}` }
                    : { borderLeft: '2px solid transparent' }
                }
              >
                {layoutMode === 'compact' ? (
                  <>
                    {toggles.timestamp ? (
                      <span className="shrink-0 font-mono text-[10px] text-[#7b788b]">
                        {msg.time}
                      </span>
                    ) : null}
                    {toggles.avatars ? (
                      <ChatUserAvatar name={msg.author} sizeClass="h-[18px] w-[18px]" />
                    ) : null}
                    {toggles.badges ? <ChatRoleBadge role={msg.role} /> : null}
                    <span
                      className="shrink-0 font-semibold"
                      style={{ color: msg.authorColor, fontSize: `${Math.round(fontSize)}px` }}
                    >
                      {msg.author}:
                    </span>
                    <span
                      className="truncate text-[#ecebf1]"
                      style={{ fontSize: `${Math.round(fontSize)}px` }}
                    >
                      {msg.text}
                    </span>
                  </>
                ) : (
                  <>
                    {toggles.avatars ? (
                      <ChatUserAvatar name={msg.author} sizeClass="mt-0.5 h-7 w-7" />
                    ) : null}
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        {toggles.badges ? <ChatRoleBadge role={msg.role} /> : null}
                        <span
                          className="font-semibold"
                          style={{ color: msg.authorColor, fontSize: `${Math.round(fontSize)}px` }}
                        >
                          {msg.author}
                        </span>
                        {toggles.timestamp ? (
                          <span className="font-mono text-[10px] text-[#7b788b]">{msg.time}</span>
                        ) : null}
                      </div>
                      <p
                        className="truncate leading-snug text-[#ecebf1]"
                        style={{ fontSize: `${Math.round(fontSize)}px` }}
                      >
                        {msg.text}
                      </p>
                    </div>
                  </>
                )}
              </div>
            ))}
          </div>
        </div>

        <div className="grid flex-1 grid-cols-1 gap-3 p-3.5 sm:grid-cols-2">
          <div className="flex flex-col justify-between rounded-xl border border-white/8 bg-[#1f1e27]/80 p-3.5">
            <div>
              <div className="flex items-center justify-between text-[10px] font-semibold text-[#9896a8]">
                <span className="inline-flex items-center gap-1.5 tracking-wider uppercase">
                  <SlidersHorizontal className="h-3 w-3" />
                  <span>Font size</span>
                </span>
                <span className="font-mono text-white">{Math.round(fontSize)}px</span>
              </div>

              <div className="relative mt-2.5 flex h-4 items-center">
                <div
                  ref={sliderTrackRef}
                  className="relative h-1.5 w-full rounded-full bg-white/10"
                >
                  <span
                    className="block h-full rounded-full bg-[#a78bfa]"
                    style={{ width: `${sliderPercent}%` }}
                  />
                  <span
                    className="pointer-events-none absolute top-1/2 h-3.5 w-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-[#a78bfa] shadow"
                    style={{ left: `${sliderPercent}%` }}
                  />
                </div>
                <input
                  type="range"
                  min={11}
                  max={22}
                  step={1}
                  value={Math.round(fontSize)}
                  aria-label="Chat font size"
                  className="absolute inset-0 h-full w-full cursor-pointer opacity-0"
                  onChange={(event) => setFont(Number(event.target.value), true)}
                />
              </div>
              <div className="mt-1 flex justify-between text-[9px] text-[#7b788b]">
                <span>11</span>
                <span>22</span>
              </div>
            </div>

            <div className="mt-3">
              <div className="mb-2 flex items-center gap-1.5 text-[10px] font-semibold tracking-wider text-[#9896a8] uppercase">
                <Settings className="h-3 w-3" />
                <span>Display</span>
              </div>

              <div className="flex flex-col gap-2">
                {DISPLAY_TOGGLES.map((item) => (
                  <div
                    key={item.id}
                    className="flex w-full items-center justify-between text-left text-[11.5px] text-[#e4e2ec]"
                  >
                    <button
                      type="button"
                      className="cursor-pointer text-left transition hover:text-white"
                      onClick={() => toggleDisplay(item.id, true)}
                    >
                      {item.label}
                    </button>
                    <span ref={(el) => setTargetRef(`toggle-${item.id}`, el)}>
                      <DesktopSwitch
                        small
                        checked={toggles[item.id]}
                        onChange={() => toggleDisplay(item.id, true)}
                      />
                    </span>
                  </div>
                ))}
              </div>
            </div>
          </div>

          <div className="flex flex-col justify-between gap-3 rounded-xl border border-white/8 bg-[#1f1e27]/80 p-3.5">
            <div>
              <div className="flex items-center gap-1.5 text-[10px] font-semibold tracking-wider text-[#9896a8] uppercase">
                <Type className="h-3 w-3" />
                <span>Chat font</span>
              </div>
              <div className="mt-1.5 flex items-center justify-between rounded-lg border border-white/10 bg-[#141319] px-2.5 py-1.5 text-[11px]">
                <div className="flex items-center gap-1.5">
                  <span className="font-medium text-white">Inter</span>
                  <span className="rounded-full border border-[#a78bfa]/35 bg-[#a78bfa]/15 px-1.5 py-0 text-[9px] text-[#c4b5fd]">
                    App font
                  </span>
                </div>
                <ChevronDown className="h-3 w-3 text-[#7b788b]" />
              </div>
            </div>

            <div>
              <div className="flex items-center gap-1.5 text-[10px] font-semibold tracking-wider text-[#9896a8] uppercase">
                <GripHorizontal className="h-3 w-3" />
                <span>Header buttons</span>
              </div>
              <div className="mt-2 flex flex-wrap gap-1.5">
                {HEADER_ACTION_CHIPS.map((chip) => {
                  const isPinned = pinnedSet.has(chip.id)
                  return (
                    <button
                      key={chip.id}
                      ref={(el) => {
                        if (chip.id === 'filters') setTargetRef('btn-filters', el)
                        if (chip.id === 'search') setTargetRef('btn-search', el)
                      }}
                      type="button"
                      className={`inline-flex cursor-pointer items-center gap-1 rounded-full border px-2 py-0.5 text-[10px] font-medium transition-colors ${
                        isPinned
                          ? 'border-[#a78bfa] bg-[#a78bfa]/18 text-[#e9d5ff]'
                          : 'border-white/10 bg-white/[0.04] text-[#c7c5d3] hover:border-white/20'
                      }`}
                      onClick={() => togglePin(chip.id, true)}
                    >
                      {renderChipIcon(chip.id, isPinned)}
                      <span>{chip.label}</span>
                    </button>
                  )
                })}
              </div>
              <div className="mt-1.5 text-[9.5px] text-[#7b788b]">
                Hidden buttons stay in the ⋯ menu.
              </div>
            </div>

            <div>
              <div className="flex items-center gap-1.5 text-[10px] font-semibold tracking-wider text-[#9896a8] uppercase">
                <MessageSquare className="h-3 w-3" />
                <span>Layout</span>
              </div>
              <div className="mt-1.5 grid grid-cols-2 gap-2">
                <button
                  ref={(el) => setTargetRef('layout-modern', el)}
                  type="button"
                  className={`flex cursor-pointer flex-col items-center gap-1.5 rounded-lg border p-2 transition-colors ${
                    layoutMode === 'modern'
                      ? 'border-[#a78bfa] bg-[#a78bfa]/12 text-[#e9d5ff]'
                      : 'border-white/10 bg-[#141319] text-[#9896a8] hover:border-white/20'
                  }`}
                  onClick={() => setLayout('modern', true)}
                >
                  <div className="flex w-full items-center gap-1.5">
                    <span className="h-2.5 w-2.5 shrink-0 rounded-full bg-white/25" />
                    <div className="flex flex-1 flex-col gap-1">
                      <span className="h-1 w-2/3 rounded bg-[#a78bfa]/60" />
                      <span className="h-1 w-full rounded bg-white/15" />
                    </div>
                  </div>
                  <span className="text-[10px] font-medium">Modern</span>
                </button>

                <button
                  ref={(el) => setTargetRef('layout-compact', el)}
                  type="button"
                  className={`flex cursor-pointer flex-col items-center gap-1.5 rounded-lg border p-2 transition-colors ${
                    layoutMode === 'compact'
                      ? 'border-[#a78bfa] bg-[#a78bfa]/12 text-[#e9d5ff]'
                      : 'border-white/10 bg-[#141319] text-[#9896a8] hover:border-white/20'
                  }`}
                  onClick={() => setLayout('compact', true)}
                >
                  <div className="flex w-full flex-col gap-1">
                    <span className="h-1 w-full rounded bg-[#a78bfa]/60" />
                    <span className="h-1 w-5/6 rounded bg-white/20" />
                    <span className="h-1 w-full rounded bg-white/15" />
                  </div>
                  <span className="text-[10px] font-medium">Compact</span>
                </button>
              </div>
            </div>
          </div>
        </div>

        {cursorVisible ? (
          <div
            className={`pointer-events-none absolute top-0 left-0 z-30 ${
              cursorDragging
                ? ''
                : 'transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)]'
            }`}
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
