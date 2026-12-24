import { ChatUserAvatar } from '@/components/app/chat-user-avatar/ChatUserAvatar'
import type { ThemePreset } from '@/data/landing'
import {
  DesktopDot,
  DesktopIcon,
  DesktopPlatformIcon,
  DesktopThemeProvider,
  resolveTheme,
  semantic,
  withAlpha,
} from '@/lib/gpuix-web'

import { PREVIEW_MESSAGES } from './consts'

interface ThemeLivePreviewProps {
  preset: ThemePreset
}

function resolveDesktopThemeForPreset(preset: ThemePreset) {
  if (preset.id === 'default-dark') {
    return resolveTheme({ theme: 'dark', themeMode: 'dark' })
  }
  if (preset.id === 'catppuccin' || preset.id === 'everforest' || preset.id === 'gruvbox') {
    return resolveTheme({ theme: preset.id, themeMode: 'dark' })
  }
  return resolveTheme({
    theme: 'custom',
    themeMode: preset.isLight ? 'light' : 'dark',
    customPalette: {
      background: preset.colors.bg,
      surface: preset.colors.surface,
      text: preset.colors.text,
      muted: preset.colors.muted,
      accent: preset.colors.accent,
    },
  })
}

export function ThemeLivePreview({ preset }: ThemeLivePreviewProps) {
  const theme = resolveDesktopThemeForPreset(preset)

  return (
    <DesktopThemeProvider theme={theme}>
      <div
        className="flex h-full w-full flex-col overflow-hidden rounded-xl border transition-colors duration-200 select-none"
        style={{
          backgroundColor: theme.bg,
          borderColor: theme.border,
          color: theme.text,
        }}
      >
        <div
          className="flex h-10 shrink-0 items-center justify-between border-b px-2.5 transition-colors duration-200"
          style={{ backgroundColor: theme.navBg, borderColor: theme.border }}
        >
          <div className="flex min-w-0 items-center gap-1">
            <div className="flex items-center gap-0.5 pr-1.5">
              <span
                className="inline-flex h-7 w-7 items-center justify-center rounded-md"
                style={{ backgroundColor: theme.accent.tint15, color: theme.accent.primary }}
              >
                <DesktopIcon name="chat" size={16} color={theme.accent.primary} />
              </span>
              <span className="inline-flex h-7 w-7 items-center justify-center rounded-md">
                <DesktopIcon name="globe" size={16} color={theme.text2} />
              </span>
              <span className="inline-flex h-7 w-7 items-center justify-center rounded-md">
                <DesktopIcon name="settings" size={16} color={theme.text2} />
              </span>
            </div>
            <span className="mx-1 h-4 w-px shrink-0" style={{ backgroundColor: theme.border }} />
            <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md">
              <DesktopIcon name="search" size={14} color={theme.text} />
            </span>

            <div
              className="mt-1.5 hidden items-center gap-[5px] px-[9px] pt-[5px] pb-1 text-xs font-medium sm:flex"
              style={{ color: theme.text2 }}
            >
              <DesktopIcon name="home" size={13} color={theme.text2} />
              <span>My channels</span>
            </div>

            <div
              className="relative mt-1.5 flex items-center gap-[5px] rounded-t-[6px] border-b-2 px-[9px] pt-[5px] pb-1 text-xs font-medium transition-colors duration-200"
              style={{
                backgroundColor: theme.accent.tint10,
                borderColor: theme.accent.primary,
                color: theme.accent.primary,
              }}
            >
              <DesktopDot
                size={5}
                color={theme.accent.primary}
                style={{ position: 'absolute', top: 3, left: 2 }}
              />
              <span>satont</span>
            </div>

            <span className="inline-flex h-7 w-7 items-center justify-center">
              <DesktopIcon name="plus" size={14} color={theme.text2} />
            </span>
          </div>
        </div>

        <div
          className="flex min-h-[34px] shrink-0 flex-wrap items-center justify-between gap-2 border-b py-1 pr-2 pl-2.5 transition-colors duration-200"
          style={{ backgroundColor: theme.bg, borderColor: theme.border }}
        >
          <div className="flex min-w-0 items-center gap-1.5 text-[11px]">
            <DesktopDot size={7} color={semantic.success} />
            <span className="opacity-60" style={{ color: theme.text2 }}>
              ·
            </span>
            <span className="font-semibold" style={{ color: semantic.success }}>
              1.3K
            </span>
            <span className="hidden opacity-60 sm:inline" style={{ color: theme.text2 }}>
              ·
            </span>
            <span className="hidden truncate sm:inline" style={{ color: theme.text2 }}>
              Software &amp; Game Dev · TwirChat
            </span>
          </div>

          <div className="flex items-center gap-2">
            <DesktopIcon name="pause" size={14} color={theme.text2} />
            <DesktopIcon name="bell" size={14} color={theme.text2} />
            <DesktopIcon name="moreVertical" size={14} color={theme.text2} />
          </div>
        </div>

        <div className="flex flex-1 flex-col justify-end overflow-hidden">
          {PREVIEW_MESSAGES.map((msg) => (
            <div
              key={msg.id}
              className="flex items-start gap-2.5 border-t px-3.5 py-2.5 transition-colors duration-200 first:border-t-0"
              style={{ borderColor: theme.divider }}
            >
              <ChatUserAvatar
                name={msg.author}
                sizeClass="mt-0.5 h-7 w-7"
                fallbackBg={msg.avatarBg}
                fallbackText={msg.avatarText}
              />

              <div className="min-w-0 flex-1">
                {msg.replyTo ? (
                  <div
                    className="mb-0.5 flex items-center gap-1 truncate text-[11px]"
                    style={{ color: theme.text2 }}
                  >
                    <DesktopIcon name="reply" size={12} color={theme.text2} />
                    <span className="font-medium" style={{ color: theme.text }}>
                      {msg.replyTo.author}
                    </span>
                    <span className="truncate">: {msg.replyTo.text}</span>
                  </div>
                ) : null}

                <div className="flex items-baseline gap-1.5">
                  <span
                    className="text-[13px] font-semibold"
                    style={{ color: theme.isLight ? msg.authorColorLight : msg.authorColorDark }}
                  >
                    {msg.author}
                  </span>
                  <span className="text-[11px]" style={{ color: theme.text2 }}>
                    {msg.time}
                  </span>
                </div>

                <p className="mt-0.5 text-[13px] leading-[1.45]" style={{ color: theme.text }}>
                  {msg.replyTo ? (
                    <span
                      className="mr-1.5 inline-flex items-center gap-1 rounded-full border py-0 pr-2 pl-0.5 align-middle text-[12px] font-medium"
                      style={{
                        borderColor: theme.border,
                        backgroundColor: theme.surface,
                        color: theme.accent.primary,
                      }}
                    >
                      <ChatUserAvatar name={msg.replyTo.author} sizeClass="h-4 w-4" />
                      <span>@{msg.replyTo.author}</span>
                    </span>
                  ) : null}
                  <span>{msg.text}</span>
                  {msg.link ? (
                    <span
                      className="font-medium underline underline-offset-2"
                      style={{ color: theme.link }}
                    >
                      {msg.link}
                    </span>
                  ) : null}
                </p>
              </div>
            </div>
          ))}
        </div>

        <div
          className="flex min-h-[38px] shrink-0 items-center gap-1.5 border-t px-1.5 py-1 transition-colors duration-200"
          style={{ backgroundColor: theme.bg, borderColor: theme.border }}
        >
          <div
            className="flex shrink-0 items-center border-r pr-[5px]"
            style={{ borderColor: theme.border }}
          >
            <span
              className="inline-flex h-7 w-6 items-center justify-center rounded-[5px]"
              style={{ backgroundColor: withAlpha('#9146ff', 0.16) }}
            >
              <DesktopPlatformIcon platform="twitch" size={14} />
            </span>
          </div>
          <span className="flex-1 text-[13px] opacity-60" style={{ color: theme.text2 }}>
            Send a message...
          </span>
          <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center">
            <DesktopIcon name="smile" size={16} color={theme.text2} />
          </span>
          <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center opacity-45">
            <DesktopIcon name="send" size={15} color={theme.text2} />
          </span>
        </div>
      </div>
    </DesktopThemeProvider>
  )
}
