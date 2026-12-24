export interface ThemePreviewMessage {
  id: string
  initial: string
  avatarBg: string
  avatarText: string
  author: string
  authorColorDark: string
  authorColorLight: string
  time: string
  replyTo?: { author: string; text: string }
  text: string
  link?: string
}
