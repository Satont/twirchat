export enum PlatformKind {
  Twitch = 'twitch',
  Kick = 'kick',
  Youtube = 'youtube',
  VkPlay = 'vkplay',
}

export enum ActiveTab {
  MyChannels = 'my-channels',
  Kick = 'kick',
}

export interface EmoteDef {
  id: string
  name: string
  provider: '7TV' | 'BTTV' | 'FFZ'
  glyph: string
  bg: string
  accent: string
}

export interface MessagePart {
  text: string
  kind?: 'mention' | 'link' | 'emote'
  emote?: EmoteDef
}

export interface ChatFeedMessage {
  uid: number
  kind: 'message'
  platform: PlatformKind
  initial: string
  avatarBg: string
  avatarText: string
  author: string
  authorColor: string
  time: string
  firstMessage?: boolean
  replyTo?: { author: string; text: string }
  parts: MessagePart[]
}

export interface ChatFeedAnnouncement {
  uid: number
  kind: 'announcement'
  initial: string
  avatarBg: string
  avatarText: string
  author: string
  authorColor: string
  time: string
  text: string
}

export interface ChatFeedAutoMod {
  uid: number
  kind: 'automod'
  reason: string
  time: string
  author: string
  text: string
  decision: 'pending' | 'allowed' | 'denied'
}

export interface ChatFeedDonation {
  uid: number
  kind: 'donation'
  author: string
  amount: string
  time: string
  message: string
}

export type ChatFeedItem =
  | ChatFeedMessage
  | ChatFeedAnnouncement
  | ChatFeedAutoMod
  | ChatFeedDonation

export type FeedTemplate =
  | Omit<ChatFeedMessage, 'uid' | 'time'>
  | Omit<ChatFeedAnnouncement, 'uid' | 'time'>
  | Omit<ChatFeedAutoMod, 'uid' | 'time' | 'decision'>
  | Omit<ChatFeedDonation, 'uid' | 'time'>
