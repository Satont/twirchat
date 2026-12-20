export enum RowKind {
  Chat = 'chat',
  Automod = 'automod',
  Donation = 'donation',
}

export enum AutoModState {
  Held = 'held',
  Allowed = 'allowed',
  Denied = 'denied',
}

export enum DonationProvider {
  DonationAlerts = 'DonationAlerts',
  DonatePay = 'DonatePay',
}

export interface ModFeedRow {
  uid: number
  kind: RowKind
  time: string
  initial?: string
  avatarBg?: string
  avatarText?: string
  author: string
  authorColor?: string
  text: string
  reason?: string
  autoModState?: AutoModState
  amount?: string
  provider?: DonationProvider
}

export type ModFeedRowTemplate = Omit<ModFeedRow, 'uid' | 'time'>
export type InitialModFeedRow = Omit<ModFeedRow, 'uid'>
