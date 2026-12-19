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

export interface ChatImageFetchResult {
  bytes: Uint8Array
  title?: string
  description?: string
  avatar?: boolean
  caption?: CaptionToken[]
}
