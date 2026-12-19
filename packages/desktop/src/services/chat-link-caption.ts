import { decodeHTML } from 'entities'
import { z } from 'zod'

export const captionTokenSchema = z.object({
  text: z.string(),
  bold: z.boolean().optional(),
  italic: z.boolean().optional(),
  underline: z.boolean().optional(),
  strikethrough: z.boolean().optional(),
  href: z.string().optional(),
})

export type CaptionToken = z.infer<typeof captionTokenSchema>

const MESSAGE_TEXT = '<div class="tgme_widget_message_text'
const TAG = /<\/?([a-z0-9-]+)\b([^>]*)>/giu
const EMOJI = /<tg-emoji\b[^>]*>[\s\S]*?<b>([\s\S]*?)<\/b>[\s\S]*?<\/tg-emoji>/giu

export const MAX_TELEGRAM_CAPTION_CHARS = 450

export function trimCaptionTokens(tokens: CaptionToken[], limit: number): CaptionToken[] {
  if (limit <= 0) return []
  let remaining = limit
  const result: CaptionToken[] = []
  let truncated = false

  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i]
    if (!token) continue
    const chars = Array.from(token.text)
    if (chars.length <= remaining) {
      result.push(token)
      remaining -= chars.length
      if (remaining === 0 && i < tokens.length - 1) {
        truncated = true
        break
      }
      continue
    }

    result.push({ ...token, text: `${chars.slice(0, remaining).join('')}…` })
    return result
  }

  if (truncated) {
    const last = result.at(-1)
    if (last && !last.text.endsWith('…')) {
      result[result.length - 1] = { ...last, text: `${last.text}…` }
    }
  }

  return result
}

function tokenize(html: string): CaptionToken[] {
  const tokens: CaptionToken[] = []
  let bold = 0
  let italic = 0
  let underline = 0
  let strikethrough = 0
  const hrefs: string[] = []
  let cursor = 0

  function pushText(raw: string): void {
    const text = decodeHTML(raw)
    if (!text) return
    const href = hrefs.at(-1)
    const last = tokens.at(-1)
    const sameStyle =
      last &&
      last.bold === bold > 0 &&
      last.italic === italic > 0 &&
      last.underline === underline > 0 &&
      last.strikethrough === strikethrough > 0 &&
      last.href === href &&
      !last.text.includes('\n') &&
      !text.includes('\n')
    if (sameStyle && last) {
      last.text = `${last.text}${text}`
      return
    }
    tokens.push({
      text,
      ...(bold > 0 ? { bold: true } : {}),
      ...(italic > 0 ? { italic: true } : {}),
      ...(underline > 0 ? { underline: true } : {}),
      ...(strikethrough > 0 ? { strikethrough: true } : {}),
      ...(href ? { href } : {}),
    })
  }

  for (const match of html.matchAll(TAG)) {
    pushText(html.slice(cursor, match.index))
    const name = (match[1] ?? '').toLowerCase()
    const attrs = match[2] ?? ''
    const closing = match[0].startsWith('</')
    const isEmoji = /\bclass="[^"]*\bemoji\b[^"]*"/iu.test(attrs)
    if (name === 'br') tokens.push({ text: '\n' })
    else if ((name === 'b' || name === 'strong') && !isEmoji)
      bold = Math.max(0, bold + (closing ? -1 : 1))
    else if ((name === 'i' || name === 'em') && !isEmoji)
      italic = Math.max(0, italic + (closing ? -1 : 1))
    else if (name === 'u' || name === 'ins') underline = Math.max(0, underline + (closing ? -1 : 1))
    else if (name === 's' || name === 'strike' || name === 'del')
      strikethrough = Math.max(0, strikethrough + (closing ? -1 : 1))
    else if (name === 'a') {
      if (closing) hrefs.pop()
      else {
        const href = attrs.match(/\bhref="([^"]*)"/iu)?.[1]
        hrefs.push(href ? decodeHTML(href) : '')
      }
    }
    cursor = (match.index ?? 0) + match[0].length
  }
  pushText(html.slice(cursor))
  return tokens
}

/** Reads the caption of one post from a Telegram instant-view page. */
export function parseTelegramCaption(html: string, postKey: string): CaptionToken[] {
  const marker = `data-post="${postKey}"`
  const start = html.indexOf(marker)
  if (start < 0) return []
  const next = html.indexOf('data-post="', start + marker.length)
  const section = html.slice(start, next > start ? next : start + 128 * 1024)
  const textStart = section.indexOf(MESSAGE_TEXT)
  if (textStart < 0) return []
  const contentStart = section.indexOf('>', textStart + MESSAGE_TEXT.length)
  const contentEnd = section.indexOf('</div>', contentStart)
  if (contentStart < 0 || contentEnd < 0) return []
  return trimCaptionTokens(
    tokenize(section.slice(contentStart + 1, contentEnd).replace(EMOJI, '$1')),
    MAX_TELEGRAM_CAPTION_CHARS,
  )
}
