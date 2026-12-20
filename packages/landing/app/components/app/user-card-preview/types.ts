export enum UserCardTab {
  Profile = 'profile',
  Moderation = 'moderation',
  Notes = 'notes',
  History = 'history',
}

export interface TabItem {
  id: UserCardTab
  label: string
}

export interface PreviewChatMessage {
  initial: string
  bg: string
  fg: string
  author: string
  color: string
  text: string
}

export interface HistoryMessage {
  time: string
  text: string
}
