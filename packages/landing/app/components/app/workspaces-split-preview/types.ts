export type AccountHandle = '@pixelharbor' | '@harbormod' | '@pixelarchive'

export enum PaneSide {
  Left = 'left',
  Right = 'right',
}

export interface AccountOption {
  handle: AccountHandle
  initial: string
  avatarBg: string
  avatarText: string
  authorColor: string
  subtitle?: string
  isMod?: boolean
}

export interface SplitChatMessage {
  uid: number
  initial: string
  avatarBg: string
  avatarText: string
  author: string
  authorColor: string
  time: string
  text: string
  isMod?: boolean
}

export type SplitChatMessageTemplate = Omit<SplitChatMessage, 'uid' | 'time'>
