import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import { ChatRoleBadge } from '@/components/app/chat-role-badge/ChatRoleBadge'
import { ChatUserAvatar } from '@/components/app/chat-user-avatar/ChatUserAvatar'
import { usePreviewVisibility } from '@/hooks/app/usePreviewVisibility'
import {
  DesktopDot,
  DesktopIcon,
  DesktopPlatformIcon,
  DesktopThemeProvider,
  darkTheme,
  semantic,
  withAlpha,
} from '@/lib/gpuix-web'

import { COMMANDS, DEMO_SCENARIOS, INITIAL_CHAT, MAX_MESSAGES } from './consts'
import type { BotChatMessage, BotCommandItem } from './types'

const MENTION_PATTERN = /(@[A-Za-z0-9_]+)/g

function parseMentionSegments(text: string): Array<{ text: string; isMention: boolean }> {
  return text
    .split(MENTION_PATTERN)
    .filter((segment) => segment.length > 0)
    .map((segment) => ({ text: segment, isMention: segment.startsWith('@') }))
}

function formatClock(clockSec: number): string {
  const hh = String(Math.floor(clockSec / 3600) % 24).padStart(2, '0')
  const mm = String(Math.floor((clockSec % 3600) / 60)).padStart(2, '0')
  const ss = String(clockSec % 60).padStart(2, '0')
  return `${hh}:${mm}:${ss}`
}

export function BotAutocompletePreview() {
  const rootRef = useRef<HTMLDivElement | null>(null)
  const isVisible = usePreviewVisibility(rootRef)

  const nextUidRef = useRef(INITIAL_CHAT.length + 1)
  const clockSecRef = useRef(20 * 3600 + 44 * 60 + 24)
  const pendingTimersRef = useRef<Set<ReturnType<typeof setTimeout>>>(new Set())
  const disposedRef = useRef(false)
  const userInteractedRef = useRef(false)
  const scenarioIdxRef = useRef(0)

  const [messages, setMessages] = useState<BotChatMessage[]>(() =>
    INITIAL_CHAT.map((msg, idx) => ({ ...msg, uid: idx + 1 })),
  )
  const [inputText, setInputText] = useState('')
  const [popupOpen, setPopupOpen] = useState(false)
  const [activeCommand, setActiveCommand] = useState('!song')

  const filteredCommands = useMemo<BotCommandItem[]>(() => {
    const q = inputText.trim().toLowerCase()
    if (!q) return COMMANDS
    const matches = COMMANDS.filter((item) => item.command.toLowerCase().startsWith(q))
    return matches.length > 0 ? matches : COMMANDS
  }, [inputText])

  const clearTimers = useCallback((): void => {
    for (const id of pendingTimersRef.current) {
      clearTimeout(id)
    }
    pendingTimersRef.current.clear()
  }, [])

  const scheduleLater = useCallback((fn: () => void, ms: number): void => {
    const id = setTimeout(() => {
      pendingTimersRef.current.delete(id)
      if (!disposedRef.current) fn()
    }, ms)
    pendingTimersRef.current.add(id)
  }, [])

  const appendMessage = useCallback((msg: Omit<BotChatMessage, 'uid' | 'time'>): void => {
    clockSecRef.current += 5
    const nextItem: BotChatMessage = {
      ...msg,
      uid: nextUidRef.current++,
      time: formatClock(clockSecRef.current),
    }
    setMessages((prev) => {
      const next = [...prev, nextItem]
      return next.length > MAX_MESSAGES ? next.slice(next.length - MAX_MESSAGES) : next
    })
  }, [])

  const sendCommand = useCallback(
    (item: BotCommandItem): void => {
      appendMessage({
        initial: 'I',
        avatarBg: '#c4b5fd',
        avatarText: '#2e1065',
        author: 'infybtw',
        authorColor: '#c4b5fd',
        text: item.command,
      })
      scheduleLater(() => {
        appendMessage({
          initial: item.botInitial,
          avatarBg: item.botBg,
          avatarText: item.botFg,
          author: item.botName,
          authorColor: item.botColor,
          text: item.replyText,
          isBot: true,
        })
      }, 420)
    },
    [appendMessage, scheduleLater],
  )

  const selectManualCommand = useCallback(
    (item: BotCommandItem): void => {
      userInteractedRef.current = true
      clearTimers()
      setActiveCommand(item.command)
      setInputText(item.command)
      scheduleLater(() => {
        setPopupOpen(false)
        setInputText('')
        sendCommand(item)
      }, 320)
    },
    [clearTimers, scheduleLater, sendCommand],
  )

  useEffect(() => {
    disposedRef.current = false
    return () => {
      disposedRef.current = true
      clearTimers()
    }
  }, [clearTimers])

  useEffect(() => {
    if (!isVisible) {
      clearTimers()
      setPopupOpen(false)
      setInputText('')
      return
    }

    if (userInteractedRef.current || pendingTimersRef.current.size > 0) return

    const runNextScenario = (): void => {
      if (disposedRef.current || userInteractedRef.current) return
      const scenario = DEMO_SCENARIOS[scenarioIdxRef.current % DEMO_SCENARIOS.length]
      scenarioIdxRef.current += 1
      if (!scenario) return

      const targetItem = COMMANDS.find((c) => c.command === scenario.command)
      if (!targetItem) return

      setInputText('')
      setPopupOpen(false)
      const chars = scenario.typedPrefix.split('')
      chars.forEach((ch, idx) => {
        scheduleLater(
          () => {
            setInputText((prev) => prev + ch)
            setPopupOpen(true)
            setActiveCommand(targetItem.command)
          },
          380 + idx * 240,
        )
      })

      const afterTypeMs = 380 + chars.length * 240 + 750
      scheduleLater(() => {
        setInputText(targetItem.command)
      }, afterTypeMs)
      scheduleLater(() => {
        setPopupOpen(false)
        setInputText('')
        sendCommand(targetItem)
      }, afterTypeMs + 750)
      scheduleLater(() => {
        runNextScenario()
      }, afterTypeMs + 2900)
    }

    scheduleLater(runNextScenario, 500)
  }, [isVisible, clearTimers, scheduleLater, sendCommand])

  return (
    <DesktopThemeProvider theme={darkTheme}>
      <div
        ref={rootRef}
        className="flex h-full min-h-[430px] flex-col overflow-hidden rounded-2xl border shadow-[0_30px_90px_-24px_rgba(0,0,0,0.95),0_0_70px_-12px_rgba(139,92,246,0.32)] select-none [overflow-anchor:none]"
        style={{
          borderColor: darkTheme.border,
          backgroundColor: darkTheme.bg,
          color: darkTheme.text,
        }}
      >
        <div
          className="flex h-10 shrink-0 items-center justify-between border-b px-2"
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
                  4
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

            <div
              className="mt-1.5 flex items-center gap-[5px] px-[9px] pt-[5px] pb-1 text-xs font-medium"
              style={{ color: darkTheme.text2 }}
            >
              <DesktopIcon name="home" size={13} color={darkTheme.text2} />
              <span className="hidden sm:inline">My channels</span>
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
          className="flex min-h-[34px] shrink-0 items-center justify-between gap-2 border-b py-1 pr-2 pl-2.5"
          style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.bg }}
        >
          <div className="flex min-w-0 items-center gap-1.5 text-[11px]">
            <DesktopDot size={7} color={semantic.success} />
            <span style={{ color: darkTheme.text2, opacity: 0.6 }}>·</span>
            <span className="font-semibold" style={{ color: semantic.success }}>
              1.3K
            </span>
            <span style={{ color: darkTheme.text2, opacity: 0.6 }}>·</span>
            <span className="truncate" style={{ color: darkTheme.text2 }}>
              Software &amp; Game Dev
            </span>
          </div>
          <div className="flex items-center gap-2">
            <DesktopIcon name="pause" size={14} color={darkTheme.text2} />
            <DesktopIcon name="bell" size={14} color={darkTheme.text2} />
            <DesktopIcon name="moreVertical" size={14} color={darkTheme.text2} />
          </div>
        </div>

        <div
          className="relative min-h-[330px] flex-1 overflow-hidden"
          style={{ backgroundColor: darkTheme.bg }}
        >
          <div className="absolute inset-x-0 bottom-0 flex flex-col">
            {messages.map((msg) => (
              <div
                key={msg.uid}
                className="flex items-start gap-2.5 border-t border-white/4.5 px-3 py-2 first:border-t-0"
              >
                <ChatUserAvatar
                  name={msg.author}
                  sizeClass="mt-0.5 h-7 w-7"
                  fallbackBg={msg.avatarBg}
                  fallbackText={msg.avatarText}
                />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-1.5">
                    {msg.isBot ? <ChatRoleBadge role="bot" /> : null}
                    <span className="text-[12px] font-semibold" style={{ color: msg.authorColor }}>
                      {msg.author}
                    </span>
                    <span className="font-mono text-[10px] text-[#7b788b]">{msg.time}</span>
                  </div>
                  <p className="mt-0.5 text-[12px] leading-snug" style={{ color: darkTheme.text }}>
                    {parseMentionSegments(msg.text).map((segment, idx) =>
                      segment.isMention ? (
                        <span
                          key={idx}
                          className="inline-flex items-center gap-1 rounded-full border border-white/12 bg-white/[0.06] py-0 pr-2 pl-0.5 align-middle text-[11.5px] font-medium text-[#86efac]"
                        >
                          <ChatUserAvatar name={segment.text} sizeClass="h-4 w-4" />
                          <span>{segment.text}</span>
                        </span>
                      ) : (
                        <span key={idx}>{segment.text}</span>
                      ),
                    )}
                  </p>
                </div>
              </div>
            ))}
          </div>

          {popupOpen ? (
            <div
              className="absolute bottom-1.5 left-2 z-20 w-[336px] max-w-[calc(100%-16px)] overflow-hidden rounded-lg border p-1 shadow-[0_4px_16px_#00000066]"
              style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.surface2 }}
            >
              <div className="flex flex-col gap-0.5">
                {filteredCommands.map((item) => (
                  <button
                    key={item.command}
                    type="button"
                    className={`flex h-8 w-full cursor-pointer items-center gap-2 rounded px-2 text-left transition-colors ${
                      activeCommand === item.command ? 'bg-[#a78bfa]/15' : 'hover:bg-white/5'
                    }`}
                    onClick={() => selectManualCommand(item)}
                  >
                    <span className="max-w-[55%] truncate text-[13px] font-semibold text-[#ecebf1]">
                      {item.command}
                    </span>
                    <span className="min-w-0 flex-1 truncate text-[11.5px] text-[#9896a8]">
                      {item.description}
                    </span>
                    <span className="shrink-0 rounded-[3px] border border-[#2f2d39] px-1 text-[10px] font-semibold text-[#9896a8]">
                      {item.botName === 'JeetBot' ? 'jeetbot' : item.botName}
                    </span>
                  </button>
                ))}
              </div>
            </div>
          ) : null}
        </div>

        <div
          className="flex min-h-[38px] shrink-0 items-center gap-1.5 border-t px-1.5 py-1 text-[13px]"
          style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.bg }}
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

          <div className="flex min-w-0 flex-1 items-center">
            {inputText ? (
              <>
                <span className="font-mono text-[13px] text-[#ecebf1]">{inputText}</span>
                <span className="ml-0.5 inline-block h-3.5 w-[1.5px] animate-pulse bg-[#a78bfa]" />
              </>
            ) : (
              <span className="text-[#9896a8]/60">Send a message...</span>
            )}
          </div>

          <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center">
            <DesktopIcon name="smile" size={16} color={darkTheme.text2} />
          </span>
          <span
            className={`inline-flex h-7 w-7 shrink-0 items-center justify-center transition-colors ${
              inputText ? '' : 'opacity-45'
            }`}
          >
            <DesktopIcon
              name="send"
              size={15}
              color={inputText ? darkTheme.accent.primary : darkTheme.text2}
            />
          </span>
        </div>
      </div>
    </DesktopThemeProvider>
  )
}
