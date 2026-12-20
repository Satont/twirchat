import { z } from 'zod'

import { parseTwitchHistoryProviders } from './api/twitch-history'
import { memeAlertsRedirectUri, type DonationOAuthCredentials } from './auth/donations'
import { isValidRedisUrl } from './cache/store'

const optionalValue = z
  .string()
  .trim()
  .transform((value) => value || undefined)
  .optional()

const envSchema = z.object({
  PORT: z.coerce.number().int().positive().default(3000),
  TWITCH_HISTORY_PROVIDERS: z
    .string()
    .optional()
    .transform((value, context) => {
      try {
        return parseTwitchHistoryProviders(value)
      } catch (error) {
        context.addIssue({
          code: 'custom',
          message: error instanceof Error ? error.message : String(error),
        })
        return z.NEVER
      }
    }),
  DATABASE_URL: z.string().min(1, 'DATABASE_URL is required'),
  REDIS_URL: optionalValue.pipe(
    z
      .string()
      .refine(isValidRedisUrl, {
        message: 'REDIS_URL must be a valid redis://, rediss://, valkey://, or valkeys:// URL',
      })
      .optional(),
  ),
  KICK_CLIENT_ID: z.string().min(1, 'KICK_CLIENT_ID is required'),
  KICK_CLIENT_SECRET: z.string().min(1, 'KICK_CLIENT_SECRET is required'),
  KICK_REDIRECT_URI: z.string().url().default('http://localhost:3000/auth/kick/callback'),
  KICK_WEBHOOK_URL: z.string().url('KICK_WEBHOOK_URL must be a valid URL'),
  KICK_WEBHOOK_SECRET: z.string().min(1, 'KICK_WEBHOOK_SECRET is required'),
  TWITCH_CLIENT_ID: z.string().min(1, 'TWITCH_CLIENT_ID is required'),
  TWITCH_CLIENT_SECRET: z.string().min(1, 'TWITCH_CLIENT_SECRET is required'),
  // Optional — enables channel resolution and the shared anonymous gRPC chat relay.
  // Get one at https://console.cloud.google.com/ → Credentials → API key.
  YOUTUBE_API_KEY: optionalValue,
  MEMEALERTS_CLIENT_ID: optionalValue,
  MEMEALERTS_CLIENT_SECRET: optionalValue,
  MEMEALERTS_REDIRECT_URI: optionalValue.pipe(memeAlertsRedirectUri.optional()),
})

const result = envSchema.safeParse(process.env)

if (!result.success) {
  console.error('[config] Invalid environment variables:')
  for (const issue of result.error.issues) {
    console.error(`  ${issue.path.join('.')}: ${issue.message}`)
  }
  process.exit(1)
}

export const config = result.data

const {
  MEMEALERTS_CLIENT_ID: clientId,
  MEMEALERTS_CLIENT_SECRET: clientSecret,
  MEMEALERTS_REDIRECT_URI: redirectUri,
} = config

export const memeAlertsOAuthCredentials: DonationOAuthCredentials | undefined =
  clientId && clientSecret && redirectUri ? { clientId, clientSecret, redirectUri } : undefined
