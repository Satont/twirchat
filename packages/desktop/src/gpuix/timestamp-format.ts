import type { TimestampFormat } from '@twirchat/shared/types'

import { t } from '../i18n'

const FORMATTERS: Record<TimestampFormat, Intl.DateTimeFormat> = {
  'HH:MM:SS': new Intl.DateTimeFormat(undefined, {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hourCycle: 'h23',
  }),
  'HH:MM': new Intl.DateTimeFormat(undefined, {
    hour: '2-digit',
    minute: '2-digit',
    hourCycle: 'h23',
  }),
  'HH:MM:SS.sss': new Intl.DateTimeFormat(undefined, {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    fractionalSecondDigits: 3,
    hourCycle: 'h23',
  }),
  'hh:MM A': new Intl.DateTimeFormat(undefined, {
    hour: '2-digit',
    minute: '2-digit',
    hour12: true,
  }),
  'hh:MM:SS A': new Intl.DateTimeFormat(undefined, {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: true,
  }),
}

export function timestampSize(fontSize: number): number {
  return Math.max(10, Math.round(fontSize * 0.78))
}

export function formatMessageTime(ts: Date, format: TimestampFormat = 'HH:MM:SS'): string {
  return Number.isNaN(ts.getTime()) ? t('chatMessages.invalidDate') : FORMATTERS[format].format(ts)
}
