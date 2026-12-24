import { Check, GripVertical } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'

import {
  ChatRoleBadge,
  type ChatRoleBadgeKind,
} from '@/components/app/chat-role-badge/ChatRoleBadge'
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

import {
  ACCOUNTS,
  LEFT_LINES,
  LEFT_SCRIPT,
  MAX_VISIBLE,
  PANE_SIDES,
  RIGHT_LINES,
  RIGHT_SCRIPT,
} from './consts'
import {
  PaneSide,
  type AccountHandle,
  type SplitChatMessage,
  type SplitChatMessageTemplate,
} from './types'
import { formatTime, getAccount } from './utils'

function roleForMessage(msg: SplitChatMessage): ChatRoleBadgeKind | null {
  if (msg.isMod || msg.author === 'infybtw') return 'mod'
  if (msg.author === 'Satont') return 'broadcaster'
  if (msg.author === 'alexue4') return 'sub'
  if (msg.author === 'Lanxre') return 'vip'
  if (msg.author === 'TwirApp' || msg.author === 'TwirBot') return 'bot'
  return null
}

function seedMessages(
  script: SplitChatMessageTemplate[],
  startSec: number,
  stepSec: number,
  startUid: number,
): SplitChatMessage[] {
  const combined = [...script, ...script.slice(0, 3)]
  return combined.map((tpl, idx) => ({
    ...tpl,
    uid: startUid + idx,
    time: formatTime(startSec + idx * stepSec),
  }))
}

export function WorkspacesSplitPreview() {
  const rootRef = useRef<HTMLDivElement | null>(null)
  const isVisible = usePreviewVisibility(rootRef)

  const [leftMessages, setLeftMessages] = useState<SplitChatMessage[]>(() =>
    seedMessages(LEFT_SCRIPT, 20 * 3600 + 42 * 60, 5, 1),
  )
  const [rightMessages, setRightMessages] = useState<SplitChatMessage[]>(() =>
    seedMessages(RIGHT_SCRIPT, 20 * 3600 + 42 * 60 + 2, 7, 100),
  )

  const [leftAccount, setLeftAccount] = useState<AccountHandle>('@infybtw')
  const [rightAccount, setRightAccount] = useState<AccountHandle>('@Satont')
  const [openPicker, setOpenPicker] = useState<PaneSide | null>(null)
  const [leftDraft, setLeftDraft] = useState('')
  const [rightDraft, setRightDraft] = useState('')

  const leftAccountRef = useRef(leftAccount)
  leftAccountRef.current = leftAccount
  const rightAccountRef = useRef(rightAccount)
  rightAccountRef.current = rightAccount
  const openPickerRef = useRef(openPicker)
  openPickerRef.current = openPicker
  const pausedRef = useRef(false)

  const nextUidRef = useRef(200)
  const leftClockRef = useRef(20 * 3600 + 42 * 60 + (LEFT_SCRIPT.length + 3) * 5)
  const rightClockRef = useRef(20 * 3600 + 42 * 60 + 2 + (RIGHT_SCRIPT.length + 3) * 7)
  const leftScriptIndexRef = useRef(3)
  const rightScriptIndexRef = useRef(3)
  const leftLineIdxRef = useRef(0)
  const rightLineIdxRef = useRef(0)
  const turnSideRef = useRef<PaneSide>(PaneSide.Left)
  const runGenRef = useRef(0)
  const disposedRef = useRef(false)

  const makeMsg = useCallback((side: PaneSide, tpl: SplitChatMessageTemplate): SplitChatMessage => {
    const uid = nextUidRef.current++
    const time = formatTime(side === PaneSide.Left ? leftClockRef.current : rightClockRef.current)
    if (side === PaneSide.Left) leftClockRef.current += 5
    else rightClockRef.current += 7
    return { ...tpl, uid, time }
  }, [])

  const pushMessage = useCallback((side: PaneSide, msg: SplitChatMessage): void => {
    const updater = (prev: SplitChatMessage[]): SplitChatMessage[] => {
      const next = [...prev, msg]
      return next.length > MAX_VISIBLE ? next.slice(next.length - MAX_VISIBLE) : next
    }
    if (side === PaneSide.Left) setLeftMessages(updater)
    else setRightMessages(updater)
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
      setLeftDraft('')
      setRightDraft('')
      return
    }

    const gen = ++runGenRef.current
    const isRunning = (): boolean => !disposedRef.current && gen === runGenRef.current

    const nextBackgroundTemplate = (side: PaneSide): SplitChatMessageTemplate | null => {
      const script = side === PaneSide.Left ? LEFT_SCRIPT : RIGHT_SCRIPT
      const activeAuthor = (
        side === PaneSide.Left ? leftAccountRef.current : rightAccountRef.current
      ).slice(1)
      const pool = script.filter((item) => item.author !== activeAuthor)
      if (pool.length === 0) return null
      const idx =
        side === PaneSide.Left ? leftScriptIndexRef.current++ : rightScriptIndexRef.current++
      return pool[idx % pool.length] ?? null
    }

    const leftTimer = setInterval(() => {
      if (pausedRef.current || openPickerRef.current !== null) return
      const tpl = nextBackgroundTemplate(PaneSide.Left)
      if (tpl) pushMessage(PaneSide.Left, makeMsg(PaneSide.Left, tpl))
    }, 2400)

    let rightTimer: ReturnType<typeof setInterval> | null = null
    const rightStartTimer = setTimeout(() => {
      if (!isRunning()) return
      rightTimer = setInterval(() => {
        if (pausedRef.current || openPickerRef.current !== null) return
        const tpl = nextBackgroundTemplate(PaneSide.Right)
        if (tpl) pushMessage(PaneSide.Right, makeMsg(PaneSide.Right, tpl))
      }, 3150)
    }, 1100)

    const waitMs = (ms: number): Promise<boolean> =>
      new Promise((resolve) => {
        const start = Date.now()
        const tick = (): void => {
          if (!isRunning()) {
            resolve(false)
            return
          }
          if (pausedRef.current || openPickerRef.current !== null) {
            setTimeout(tick, 180)
            return
          }
          const elapsed = Date.now() - start
          if (elapsed >= ms) {
            resolve(true)
            return
          }
          setTimeout(tick, Math.min(80, ms - elapsed))
        }
        setTimeout(tick, Math.min(80, ms))
      })

    const runPaneTypingLoop = async (): Promise<void> => {
      if (!(await waitMs(1500))) return
      while (isRunning()) {
        const side = turnSideRef.current
        turnSideRef.current = side === PaneSide.Left ? PaneSide.Right : PaneSide.Left
        const line =
          side === PaneSide.Left
            ? LEFT_LINES[leftLineIdxRef.current++ % LEFT_LINES.length]
            : RIGHT_LINES[rightLineIdxRef.current++ % RIGHT_LINES.length]

        if (!line) return
        const setDraft = side === PaneSide.Left ? setLeftDraft : setRightDraft
        setDraft('')

        const chars = Array.from(line)
        for (let i = 0; i < chars.length; i += 1) {
          if (!isRunning()) return
          setDraft(chars.slice(0, i + 1).join(''))
          const delay = chars[i] === ' ' ? 65 : 44
          if (!(await waitMs(delay))) return
        }

        if (!(await waitMs(340))) return

        const acc = getAccount(
          side === PaneSide.Left ? leftAccountRef.current : rightAccountRef.current,
        )
        pushMessage(
          side,
          makeMsg(side, {
            initial: acc.initial,
            avatarBg: acc.avatarBg,
            avatarText: acc.avatarText,
            author: acc.handle.slice(1),
            authorColor: acc.authorColor,
            isMod: acc.isMod,
            text: line,
          }),
        )
        setDraft('')
        if (!(await waitMs(2200))) return
      }
    }

    runPaneTypingLoop().catch(() => undefined)

    return () => {
      runGenRef.current += 1
      clearInterval(leftTimer)
      clearTimeout(rightStartTimer)
      if (rightTimer !== null) clearInterval(rightTimer)
    }
  }, [isVisible, makeMsg, pushMessage])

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
        onMouseEnter={() => {
          pausedRef.current = true
        }}
        onMouseLeave={() => {
          pausedRef.current = false
        }}
      >
        <div
          className="flex h-10 shrink-0 items-center justify-between border-b px-2"
          style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.navBg }}
        >
          <div className="flex min-w-0 items-center gap-1">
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
              <span className="hidden h-7 w-7 items-center justify-center rounded-md sm:inline-flex">
                <DesktopIcon name="settings" size={16} color={darkTheme.text2} />
              </span>
            </div>
            <span className="mx-1 h-4 w-px shrink-0 bg-white/15" />
            <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md">
              <DesktopIcon name="search" size={14} color="#c8c5d6" />
            </span>

            <div className="mt-1.5 hidden items-center gap-[5px] px-[9px] pt-[5px] pb-1 text-xs font-medium text-[#9896a8] sm:flex">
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
              <span>Live workspace</span>
            </div>

            <span className="inline-flex h-7 w-6 items-center justify-center">
              <DesktopIcon name="plus" size={14} color={darkTheme.text2} />
            </span>
          </div>
        </div>

        <div className="grid min-h-0 flex-1 grid-cols-1 divide-y divide-[#2f2d39] sm:grid-cols-2 sm:divide-x sm:divide-y-0">
          {PANE_SIDES.map((side) => {
            const isLeft = side === PaneSide.Left
            const account = isLeft ? leftAccount : rightAccount
            const messages = isLeft ? leftMessages : rightMessages
            const draft = isLeft ? leftDraft : rightDraft
            const platform = isLeft ? 'twitch' : 'kick'

            return (
              <div key={side} className="relative flex min-h-0 flex-col">
                <div
                  className="relative border-b px-2.5 py-2"
                  style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.bg }}
                >
                  <div className="flex items-center justify-between gap-1.5">
                    <div className="flex min-w-0 items-center gap-1.5 text-[11px]">
                      <GripVertical className="h-3 w-3 shrink-0 text-white/25" />
                      <DesktopDot size={7} color={semantic.success} />
                      <DesktopPlatformIcon platform={platform} size={12} />
                      <span className="truncate font-semibold tracking-wide text-[#ecebf1]">
                        SATONT
                      </span>
                    </div>

                    <button
                      type="button"
                      className="inline-flex h-5.5 shrink-0 cursor-pointer items-center gap-[5px] rounded-[11px] bg-white/[0.05] pr-2 pl-[3px] text-[11px] font-semibold text-[#ecebf1] transition hover:bg-white/[0.09]"
                      onClick={() => setOpenPicker((prev) => (prev === side ? null : side))}
                    >
                      <ChatUserAvatar name={account} sizeClass="h-4 w-4" />
                      <span>{account}</span>
                    </button>
                  </div>

                  <div className="mt-1.5 flex items-center justify-between gap-2 text-[11px] text-[#9896a8]">
                    <span className="flex items-center gap-1.5">
                      <span className="font-semibold" style={{ color: semantic.success }}>
                        {isLeft ? '1.3K' : '386'}
                      </span>
                      <span className="text-[#9896a8]/60">·</span>
                      <span>{isLeft ? 'Art' : 'Gaming'}</span>
                    </span>
                    <div className="flex items-center gap-1.5">
                      <DesktopIcon name="pause" size={14} color={darkTheme.text2} />
                      <DesktopIcon name="bell" size={14} color={darkTheme.text2} />
                      <DesktopIcon name="moreVertical" size={14} color={darkTheme.text2} />
                    </div>
                  </div>

                  {openPicker === side ? (
                    <div
                      className="absolute top-10 right-2.5 z-20 w-52 overflow-hidden rounded-[7px] border p-1 shadow-[0_5px_18px_#00000060]"
                      style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.popover }}
                    >
                      <div className="px-3 py-1.5 text-[10px] font-medium text-[#9896a8]">
                        Send in Satont as
                      </div>
                      {ACCOUNTS.map((acc) => {
                        const selected = account === acc.handle
                        return (
                          <button
                            key={acc.handle}
                            type="button"
                            className={`flex w-full cursor-pointer items-center justify-between gap-2 px-3 py-1.5 text-left text-xs transition hover:bg-white/6 ${
                              selected ? 'bg-[#a78bfa]/15 text-white' : 'text-[#ecebf1]'
                            }`}
                            onClick={() => {
                              if (isLeft) setLeftAccount(acc.handle)
                              else setRightAccount(acc.handle)
                              setOpenPicker(null)
                            }}
                          >
                            <div className="flex min-w-0 items-center gap-2">
                              <ChatUserAvatar
                                name={acc.handle}
                                sizeClass="h-5 w-5"
                                fallbackBg={acc.avatarBg}
                                fallbackText={acc.avatarText}
                              />
                              <div className="min-w-0">
                                <div className="truncate text-[11.5px] font-medium">
                                  {acc.handle}
                                </div>
                                {acc.subtitle ? (
                                  <div className="text-[9.5px] text-[#9896a8]">{acc.subtitle}</div>
                                ) : null}
                              </div>
                            </div>
                            {selected ? (
                              <Check className="h-3.5 w-3.5 shrink-0 text-[#a78bfa]" />
                            ) : null}
                          </button>
                        )
                      })}
                    </div>
                  ) : null}
                </div>

                <div className="relative min-h-[360px] flex-1 overflow-hidden">
                  <div className="pointer-events-none absolute inset-x-0 top-0 z-10 h-5 bg-gradient-to-b from-[#17161c] to-transparent" />
                  <div className="absolute inset-x-0 bottom-0 flex flex-col">
                    {messages.map((msg) => {
                      const role = roleForMessage(msg)
                      return (
                        <div
                          key={msg.uid}
                          className="flex shrink-0 items-start gap-2 border-t border-white/4.5 px-2.5 py-1.5 first:border-t-0"
                        >
                          <ChatUserAvatar
                            name={msg.author}
                            sizeClass="mt-0.5 h-7 w-7"
                            fallbackBg={msg.avatarBg}
                            fallbackText={msg.avatarText}
                          />
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-1.5">
                              {role ? <ChatRoleBadge role={role} platform={platform} /> : null}
                              <span
                                className="truncate text-[12px] font-semibold"
                                style={{ color: msg.authorColor }}
                              >
                                {msg.author}
                              </span>
                              <span className="text-[10px] text-[#9896a8]">{msg.time}</span>
                            </div>
                            <p className="mt-0.5 text-[12px] leading-[1.35] text-[#ecebf1]">
                              {msg.text}
                            </p>
                          </div>
                        </div>
                      )
                    })}
                  </div>
                </div>

                <div
                  className="flex min-h-[38px] shrink-0 items-end gap-1.5 border-t px-1.5 py-1"
                  style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.bg }}
                >
                  <div
                    className="flex shrink-0 items-center border-r pr-[5px]"
                    style={{ borderColor: darkTheme.border }}
                  >
                    <span
                      className="relative inline-flex h-7 w-6 items-center justify-center rounded-[5px]"
                      style={{
                        backgroundColor: withAlpha(isLeft ? '#9146ff' : '#53fc18', 0.16),
                      }}
                    >
                      <DesktopPlatformIcon platform={platform} size={14} />
                      <ChatUserAvatar
                        name={account}
                        sizeClass="absolute right-0 bottom-0 h-3 w-3 ring-[1.5px] ring-[#17161c]"
                      />
                    </span>
                  </div>

                  <div className="flex min-h-7 min-w-0 flex-1 items-center py-1 text-[12px] leading-[1.35]">
                    {draft ? (
                      <p className="min-w-0 break-words text-[#ecebf1]">
                        <span>{draft}</span>
                        <span
                          className={`ml-0.5 inline-block h-3 w-[1.5px] animate-pulse align-middle ${
                            isLeft ? 'bg-[#a78bfa]' : 'bg-[#53fc18]'
                          }`}
                        />
                      </p>
                    ) : (
                      <span className="truncate text-[#9896a8]/60">Send as {account}...</span>
                    )}
                  </div>

                  <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center">
                    <DesktopIcon name="smile" size={16} color={darkTheme.text2} />
                  </span>
                  <span
                    className={`inline-flex h-7 w-7 shrink-0 items-center justify-center transition-colors ${
                      draft ? '' : 'opacity-45'
                    }`}
                  >
                    <DesktopIcon
                      name="send"
                      size={15}
                      color={draft ? darkTheme.accent.primary : darkTheme.text2}
                    />
                  </span>
                </div>
              </div>
            )
          })}
        </div>
      </div>
    </DesktopThemeProvider>
  )
}
