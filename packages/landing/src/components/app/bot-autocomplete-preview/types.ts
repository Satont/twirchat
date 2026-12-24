export interface BotCommandItem {
  command: string
  description: string
  botName: string
  badgeClass: string
  botColor: string
  botInitial: string
  botBg: string
  botFg: string
  replyText: string
}

export interface BotChatMessage {
  uid: number
  initial: string
  avatarBg: string
  avatarText: string
  author: string
  authorColor: string
  time: string
  text: string
  isBot?: boolean
}

export type BotChatMessageTemplate = Omit<BotChatMessage, 'uid'>

export interface DemoScenario {
  typedPrefix: string
  command: string
}
