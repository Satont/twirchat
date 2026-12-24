import { useEffect, useRef, useState } from 'react'

import { ChatRoleBadge } from '@/components/app/chat-role-badge/ChatRoleBadge'
import { ChatUserAvatar } from '@/components/app/chat-user-avatar/ChatUserAvatar'
import { usePreviewVisibility } from '@/hooks/app/usePreviewVisibility'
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

import { DENSITY_MESSAGES, STREAM_MESSAGES } from './consts'
import type { ChatDensityMode, DensityMessage } from './types'

const MAX_MESSAGES = 14

interface ChatDensityPreviewProps {
  mode: ChatDensityMode
}

function formatClock(clockSec: number): string {
  const hh = String(Math.floor(clockSec / 3600) % 24).padStart(2, '0')
  const mm = String(Math.floor((clockSec % 3600) / 60)).padStart(2, '0')
  return `${hh}:${mm}:${String(clockSec % 60).padStart(2, '0')}`
}

export function ChatDensityPreview({ mode }: ChatDensityPreviewProps) {
  const rootRef = useRef<HTMLDivElement | null>(null)
  const isVisible = usePreviewVisibility(rootRef)
  const nextUidRef = useRef(DENSITY_MESSAGES.length + 1)
  const clockSecRef = useRef(20 * 3600 + 42 * 60 + 20)
  const streamIdxRef = useRef(0)

  const [messages, setMessages] = useState<DensityMessage[]>(() =>
    DENSITY_MESSAGES.map((msg, idx) => ({ ...msg, uid: idx + 1 })),
  )

  useEffect(() => {
    if (!isVisible) return
    const timer = setInterval(() => {
      const item = STREAM_MESSAGES[streamIdxRef.current++ % STREAM_MESSAGES.length]
      if (!item) return
      clockSecRef.current += 4
      const nextMsg: DensityMessage = {
        ...item,
        uid: nextUidRef.current++,
        time: formatClock(clockSecRef.current),
      }
      setMessages((prev) => {
        const next = [...prev, nextMsg]
        return next.length > MAX_MESSAGES ? next.slice(next.length - MAX_MESSAGES) : next
      })
    }, 2600)
    return () => clearInterval(timer)
  }, [isVisible])

  return (
    <DesktopThemeProvider theme={darkTheme}>
      <div
        ref={rootRef}
        className="flex h-full flex-col overflow-hidden rounded-2xl border shadow-[0_30px_90px_-24px_rgba(0,0,0,0.95),0_0_70px_-12px_rgba(139,92,246,0.32)] select-none [overflow-anchor:none]"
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
              className="mt-1.5 flex items-center gap-[5px] rounded-t-[6px] border-b-2 px-[9px] pt-[5px] pb-1 text-xs font-medium"
              style={{
                borderColor: darkTheme.accent.primary,
                backgroundColor: darkTheme.accent.tint10,
                color: darkTheme.accent.primary,
              }}
            >
              <DesktopIcon name="home" size={13} color={darkTheme.accent.primary} />
              <span>My channels</span>
            </div>

            <span className="ml-1 inline-flex items-center justify-center">
              <DesktopIcon name="plus" size={14} color={darkTheme.text2} />
            </span>
          </div>
        </div>

        <div
          className="flex min-h-[34px] shrink-0 items-center justify-between border-b py-1 pr-2 pl-2.5"
          style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.bg }}
        >
          <div className="flex min-w-0 items-center gap-1.5 text-[11px]">
            <span className="truncate" style={{ color: darkTheme.text2 }}>
              Satont
            </span>
            <span style={{ color: darkTheme.text2, opacity: 0.6 }}>·</span>
            <DesktopDot size={7} color={semantic.success} />
            <span className="font-semibold" style={{ color: semantic.success }}>
              128
            </span>
            <span style={{ color: darkTheme.text2 }}>watching</span>
          </div>

          <div className="flex items-center gap-2">
            <DesktopIcon name="settings" size={13} color={darkTheme.text2} />
            <DesktopIcon name="pause" size={14} color={darkTheme.text2} />
            <DesktopIcon name="bell" size={14} color={darkTheme.text2} />
            <DesktopIcon name="moreVertical" size={14} color={darkTheme.text2} />
          </div>
        </div>

        <div
          className="relative min-h-[380px] flex-1 overflow-hidden"
          style={{ backgroundColor: darkTheme.bg }}
        >
          <div className="pointer-events-none absolute inset-x-0 top-0 z-10 h-5 bg-gradient-to-b from-[#17161c] to-transparent" />

          {mode === 'compact' ? (
            <div className="absolute inset-x-0 bottom-0 flex flex-col">
              {messages.map((msg) => (
                <div
                  key={`compact-${msg.uid}`}
                  className="flex flex-wrap items-center border-t border-l-2 px-3 py-1 text-[12px] leading-[1.35] first:border-t-0"
                  style={{
                    borderTopColor: darkTheme.divider,
                    borderLeftColor: platformColor(msg.platform),
                  }}
                >
                  <span
                    className="mr-1.5 shrink-0 font-mono text-[10.5px]"
                    style={{ color: darkTheme.text2 }}
                  >
                    {msg.time}
                  </span>
                  <ChatUserAvatar
                    name={msg.author}
                    sizeClass="mr-1.5 inline-block h-[18px] w-[18px] align-text-bottom"
                    fallbackBg={msg.avatarBg}
                    fallbackText={msg.avatarText}
                  />
                  {msg.badge ? (
                    <ChatRoleBadge
                      role={msg.badge === 'MOD' ? 'mod' : msg.badge === 'VIP' ? 'vip' : 'sub'}
                      platform={msg.platform === 'kick' ? 'kick' : 'twitch'}
                      className="mr-1.5"
                    />
                  ) : null}
                  <span className="mr-1.5 font-semibold" style={{ color: msg.authorColor }}>
                    {msg.author}:
                  </span>
                  <span style={{ color: darkTheme.text }}>{msg.text}</span>
                </div>
              ))}
            </div>
          ) : (
            <div className="absolute inset-x-0 bottom-0 flex flex-col">
              {messages.map((msg) => (
                <div
                  key={`standard-${msg.uid}`}
                  className="flex items-start gap-2.5 border-t border-l-2 px-3.5 py-2 first:border-t-0"
                  style={{
                    borderTopColor: darkTheme.divider,
                    borderLeftColor: platformColor(msg.platform),
                  }}
                >
                  <ChatUserAvatar
                    name={msg.author}
                    sizeClass="mt-0.5 h-7 w-7"
                    fallbackBg={msg.avatarBg}
                    fallbackText={msg.avatarText}
                  />

                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      {msg.badge ? (
                        <ChatRoleBadge
                          role={msg.badge === 'MOD' ? 'mod' : msg.badge === 'VIP' ? 'vip' : 'sub'}
                          platform={msg.platform === 'kick' ? 'kick' : 'twitch'}
                        />
                      ) : null}
                      <span
                        className="text-[12.5px] font-semibold"
                        style={{ color: msg.authorColor }}
                      >
                        {msg.author}
                      </span>
                      <span className="font-mono text-[10.5px] text-[#7b788b]">{msg.time}</span>
                    </div>
                    <p
                      className="mt-0.5 text-[12.5px] leading-snug"
                      style={{ color: darkTheme.text }}
                    >
                      {msg.text}
                    </p>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        <div
          className="flex min-h-[38px] shrink-0 items-center gap-1.5 border-t px-1.5 py-1 text-[13px]"
          style={{
            borderColor: darkTheme.border,
            backgroundColor: darkTheme.bg,
            color: withAlpha(darkTheme.text2, 0.6),
          }}
        >
          <div
            className="flex shrink-0 items-center gap-0.5 border-r pr-[5px]"
            style={{ borderColor: darkTheme.border }}
          >
            <span
              className="inline-flex h-7 w-6 items-center justify-center rounded-[5px]"
              style={{ backgroundColor: withAlpha('#53fc18', 0.16) }}
            >
              <DesktopPlatformIcon platform="kick" size={14} />
            </span>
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
      </div>
    </DesktopThemeProvider>
  )
}
