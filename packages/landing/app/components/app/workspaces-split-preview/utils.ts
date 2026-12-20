import { ACCOUNTS, DEFAULT_ACCOUNT } from './consts'
import type { AccountHandle, AccountOption } from './types'

export function formatTime(secsTotal: number): string {
  const s = secsTotal % 86400
  const hh = String(Math.floor(s / 3600)).padStart(2, '0')
  const mm = String(Math.floor((s % 3600) / 60)).padStart(2, '0')
  const ss = String(s % 60).padStart(2, '0')
  return `${hh}:${mm}:${ss}`
}

export function getAccount(handle: AccountHandle): AccountOption {
  return ACCOUNTS.find((account) => account.handle === handle) ?? DEFAULT_ACCOUNT
}
