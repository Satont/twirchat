import type { StyleDesc } from '@gpuix/react'
import type { NormalizedChatMessage } from '@twirchat/shared/types'
import { memo, useContext, useEffect, useMemo, useState } from 'react'

import {
  isTelegramHostUrl,
  isTelegramPostUrl,
  MAX_TELEGRAM_CAPTION_CHARS,
  trimCaptionTokens,
  type CaptionToken,
  type ChatImagePreview,
} from '../../services/chat/image-preview'
import { useBackend } from '../backend-context'
import { runUiTask } from '../hooks/run-ui-task'
import { useT } from '../hooks/use-translation'
import { claimMessageRowClick } from '../message-row-click'
import { buildMessageTokens } from '../message-tokens'
import { settingsStore } from '../state/app'
import { useDesktopWindows } from '../state/desktop-windows'
import { useStore } from '../state/use-store'
import { resolveTheme, ThemeContext, useTheme } from '../theme/context'
import { ActionButton } from './ui/Forms/Form'
import { ImageLoadingContext } from './ui/Images/RemoteImage'
import { Text } from './ui/Texts/Text'
import { WindowTitleBar } from './WindowTitleBar'

const MAX_LINKS_PER_MESSAGE = 2
// Every preview renders into the same slot so rows keep a stable height no
// matter the image aspect ratio. The slot matches the renderer's thumbnail
// box; a differing ratio is letterboxed on black instead of resizing the card.
const PREVIEW_WIDTH = 240
const PREVIEW_HEIGHT = 160
const TELEGRAM_IMAGE_HEIGHT = 100
const PREVIEW_FRAME = 4 // 1px padding + 1px border on each side
const PREVIEW_BACKGROUND = '#000000'

interface CaptionPart {
  key: string
  text: string
  bold: boolean
  italic: boolean
  underline: boolean
  strikethrough: boolean
  href?: string
}

interface CaptionLine {
  key: string
  parts: CaptionPart[]
}

function captionLines(
  description: string | undefined,
  caption: CaptionToken[] | undefined,
): CaptionLine[] {
  const source: CaptionToken[] = trimCaptionTokens(
    caption?.length ? caption : description ? [{ text: description }] : [],
    MAX_TELEGRAM_CAPTION_CHARS,
  )
  if (source.length === 0) return []
  const lines: CaptionPart[][] = [[]]
  const keys = new Map<string, number>()
  const keyFor = (base: string) => {
    const seen = keys.get(base) ?? 0
    keys.set(base, seen + 1)
    return `${base}\u0000${seen}`
  }
  for (const token of source) {
    const pieces = token.text.split('\n')
    pieces.forEach((piece, index) => {
      if (index > 0) lines.push([])
      if (!piece) return
      for (const word of piece.match(/\s*\S+\s*/gu) ?? [piece]) {
        lines.at(-1)?.push({
          key: keyFor(
            `${word}\u0000${token.bold === true}\u0000${token.italic === true}\u0000${token.underline === true}\u0000${token.strikethrough === true}\u0000${token.href ?? ''}`,
          ),
          text: word,
          bold: token.bold === true,
          italic: token.italic === true,
          underline: token.underline === true,
          strikethrough: token.strikethrough === true,
          ...(token.href ? { href: token.href } : {}),
        })
      }
    })
  }
  return lines.map((parts) => ({
    key: keyFor(`line:${parts.map((part) => part.text).join('')}`),
    parts,
  }))
}

export const ChatImagePreviews = memo(function ChatImagePreviews({
  message,
}: {
  message: NormalizedChatMessage
}) {
  const urls = useMemo(() => {
    const links = new Set<string>()
    let hasTelegramLink = false
    for (const token of buildMessageTokens(message)) {
      if (token.kind !== 'link') continue
      const telegram = isTelegramPostUrl(token.url)
      if (!telegram && isTelegramHostUrl(token.url)) continue
      // A Telegram card carries text, so a single message shows at most one of them.
      if (telegram && hasTelegramLink) continue
      links.add(token.url)
      if (telegram) hasTelegramLink = true
      if (links.size === MAX_LINKS_PER_MESSAGE) break
    }
    return [...links]
  }, [message])
  return urls.map((url) => <ChatImageThumbnail key={url} url={url} messageId={message.id} />)
})

function ChatImageThumbnail({ url, messageId }: { url: string; messageId: string }) {
  const { api } = useBackend()
  const visible = useContext(ImageLoadingContext)
  const windows = useDesktopWindows()
  const theme = useTheme()
  const { t } = useT()
  const [preview, setPreview] = useState<ChatImagePreview>()

  useEffect(() => {
    if (!visible || !windows || preview) return
    const request = new AbortController()
    api
      .getChatImagePreview(url, request.signal)
      .then((result) => {
        if (!request.signal.aborted && result) setPreview(result)
      })
      .catch(() => undefined)
    return () => request.abort()
  }, [api, preview, url, visible, windows])

  if (!preview || !windows) return null
  const telegram = isTelegramPostUrl(url)
  const label = t('chat.imagePreview.open')
  const open = () => runUiTask(windows.openImage(preview.full))
  const frame: StyleDesc = {
    alignSelf: 'flex-start',
    width: PREVIEW_WIDTH + PREVIEW_FRAME,
    maxWidth: '100%',
    marginTop: 4,
    padding: 1,
    borderRadius: 5,
    borderWidth: 1,
    borderColor: theme.border,
    cursor: 'pointer',
    hover: { borderColor: theme.accent.primary },
    focusVisible: { outlineWidth: 1, outlineColor: theme.link, outlineOffset: -2 },
  }

  if (telegram) {
    const openLink = () => runUiTask(api.openExternalUrl({ url }))
    const avatar = preview.avatar === true
    const imageBox: StyleDesc = avatar
      ? {
          width: 80,
          height: 80,
          borderRadius: 9999,
          backgroundColor: theme.fill,
          overflow: 'hidden',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          alignSelf: 'center',
        }
      : {
          width: '100%',
          height: TELEGRAM_IMAGE_HEIGHT,
          borderRadius: 4,
          backgroundColor: PREVIEW_BACKGROUND,
          overflow: 'hidden',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          position: 'relative',
        }
    const cardStyle: StyleDesc = {
      ...frame,
      width: '100%',
      display: 'flex',
      flexDirection: 'column',
      backgroundColor: theme.bg,
      paddingTop: 10,
      paddingBottom: 10,
    }
    return (
      <div
        testId={`chat-image-thumbnail-${messageId}`}
        role="button"
        aria-label={label}
        tabIndex={0}
        onClick={(event) => {
          if (
            claimMessageRowClick(event) &&
            !event.isRightClick &&
            event.button !== 2 &&
            (event.clickCount ?? 1) === 1
          )
            openLink()
        }}
        onKeyDown={(event) => {
          if (event.key !== 'enter' && event.key !== 'space') return
          event.preventDefault()
          openLink()
        }}
        style={cardStyle}
      >
        <div testId={`chat-telegram-avatar-${messageId}`} style={imageBox}>
          <img
            src={preview.thumbnail}
            objectFit={avatar ? 'scaleDown' : undefined}
            style={
              avatar
                ? { width: '100%', height: '100%', borderRadius: 9999 }
                : { width: preview.width, height: preview.height }
            }
          />
          {avatar ? null : (
            <div
              style={{
                position: 'absolute',
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
              }}
            />
          )}
        </div>
        {preview.title ? (
          <Text
            style={{
              marginTop: 8,
              paddingLeft: 8,
              paddingRight: 8,
              fontSize: 12,
              fontWeight: 700,
              color: theme.text,
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              textAlign: 'left',
            }}
          >
            {preview.title}
          </Text>
        ) : null}
        {captionLines(preview.description, preview.caption).map(({ key, parts }) => (
          <div
            key={key}
            style={{
              display: 'flex',
              flexDirection: 'row',
              flexWrap: 'wrap',
              width: '100%',
              paddingLeft: 8,
              paddingRight: 8,
              justifyContent: 'flex-start',
            }}
          >
            {parts.length === 0 ? (
              <Text style={{ fontSize: 11, color: theme.text2, whiteSpace: 'normal' }}>
                {'\u00a0'}
              </Text>
            ) : (
              parts.map((part) => (
                <Text
                  key={part.key}
                  style={{
                    fontSize: 11,
                    color: part.href ? theme.link : part.bold ? theme.text : theme.text2,
                    fontWeight: part.bold ? 800 : 400,
                    // GPUIX has no italic style; action messages use opacity for it.
                    opacity: part.italic ? 0.75 : 1,
                    whiteSpace: 'normal',
                    maxWidth: '100%',
                    ...(part.underline || part.href ? { textDecoration: 'underline' } : {}),
                    ...(part.strikethrough && !part.underline && !part.href
                      ? { textDecoration: 'line-through' }
                      : {}),
                  }}
                >
                  {part.text}
                </Text>
              ))
            )}
          </div>
        ))}
      </div>
    )
  }

  return (
    <div
      testId={`chat-image-thumbnail-${messageId}`}
      role="button"
      aria-label={label}
      tabIndex={0}
      onClick={(event) => {
        if (
          claimMessageRowClick(event) &&
          !event.isRightClick &&
          event.button !== 2 &&
          (event.clickCount ?? 1) === 1
        )
          open()
      }}
      onKeyDown={(event) => {
        if (event.key !== 'enter' && event.key !== 'space') return
        event.preventDefault()
        open()
      }}
      style={{
        ...frame,
        display: 'flex',
        height: PREVIEW_HEIGHT + PREVIEW_FRAME,
        backgroundColor: PREVIEW_BACKGROUND,
        overflow: 'hidden',
      }}
    >
      <img
        src={preview.thumbnail}
        objectFit="contain"
        style={{ width: '100%', height: '100%', borderRadius: 4 }}
      />
    </div>
  )
}

export function ChatImageWindow({ src }: { src: string }) {
  const windows = useDesktopWindows()
  const theme = resolveTheme(useStore(settingsStore))
  const { t } = useT()
  const close = () => {
    if (windows) runUiTask(windows.close())
  }
  return (
    <ThemeContext.Provider value={theme}>
      <div
        testId="chat-image-viewer"
        tabIndex={0}
        autoFocus
        onKeyDown={(event) => {
          if (event.key !== 'escape') return
          event.preventDefault()
          close()
        }}
        style={{
          display: 'flex',
          flexDirection: 'column',
          width: '100%',
          height: '100%',
          backgroundColor: theme.bg,
        }}
      >
        <WindowTitleBar title={t('chat.imagePreview.title')} />
        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            flexGrow: 1,
            minHeight: 0,
            padding: 12,
            gap: 8,
          }}
        >
          <img src={src} objectFit="contain" style={{ width: '100%', flexGrow: 1, minHeight: 0 }} />
          <ActionButton onClick={close} style={{ alignSelf: 'flex-end' }}>
            {t('common.close')}
          </ActionButton>
        </div>
      </div>
    </ThemeContext.Provider>
  )
}
