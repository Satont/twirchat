import { t } from '@desktop/i18n'

export function currentDayKey(): string {
  return new Date().toDateString()
}

export function isToday(inputDate: string | undefined | null, today: string): boolean {
  if (!inputDate) return false
  return new Date(inputDate).toDateString() === today
}

export function formatDate(inputDate: string | undefined, locale: string, today: string): string {
  if (!inputDate) return '?'
  if (isToday(inputDate, today)) return t('userCard.history.names.now')
  const isEnLocale = locale === 'en'
  return new Date(inputDate).toLocaleDateString(isEnLocale ? 'en-GB' : locale, {
    month: '2-digit',
    day: '2-digit',
    year: 'numeric',
    timeZone: 'UTC',
  })
}

export function isSameInstant(a: string | undefined, b: string | undefined): boolean {
  if (!a || !b) return false
  return new Date(a).getTime() === new Date(b).getTime()
}
