import { t } from '../../i18n'

export type UpdaterErrorKey =
  | 'runtime.updater.checkFailed'
  | 'runtime.updater.downloadFailed'
  | 'runtime.updater.installFailed'

const RATE_LIMIT_STATUSES: ReadonlySet<number> = new Set([403, 429])
const HTTP_STATUS = /\b(?:status(?:\s+code)?|http(?:\s+error)?)\s*:?\s*(\d{3})\b/iu

function isRateLimitError(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error)
  const status = Number(HTTP_STATUS.exec(message)?.[1])
  return RATE_LIMIT_STATUSES.has(status)
}

/** Translates an external updater error into the message shown to the user. */
export function updaterErrorMessage(error: unknown, fallbackKey: UpdaterErrorKey): string {
  if (isRateLimitError(error)) return t('runtime.updater.rateLimited')
  return t(fallbackKey, { error: String(error) })
}
