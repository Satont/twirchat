import { TWITCH_HELIX_BASE } from '@twirchat/shared/constants'
import { logger } from '@twirchat/shared/logger'
/**
 * Twitch Helix moderation API client
 *
 * Handles ban/timeout/untimeout and message deletion via Helix API.
 *
 * Reference: https://dev.twitch.tv/docs/api/reference#ban-user
 *            https://dev.twitch.tv/docs/api/reference#delete-chat-messages
 *            https://dev.twitch.tv/docs/api/reference#get-moderated-channels
 */
import { z } from 'zod'

import type { TwitchUserCredentials } from '../twitch-users.ts'
import {
  ModerationException,
  type TwitchBanRequest,
  type BanResult,
  type DeleteMessageResult,
  type IsModerator,
} from './types.ts'

const log = logger('twitch-moderation')

interface HelixErrorResponse {
  error: string
  status: number
  message: string
}

/**
 * Check if response is an error response
 */
function isHelixError(data: unknown): data is HelixErrorResponse {
  return z.object({ error: z.string(), status: z.number(), message: z.string() }).safeParse(data)
    .success
}

/**
 * Ban or timeout a user in a channel.
 *
 * @param credentials - Access token with `moderator:manage:banned_users` scope
 * @param broadcasterUserId - The channel owner ID (from token)
 * @param moderatorUserId - The moderator performing the action (from token)
 * @param request - Ban request (user_id, reason?, duration?)
 * @returns BanResult with success status and error details if failed
 *
 * Error cases:
 * - 403: User lacks moderator:manage:banned_users scope, or is not a moderator in channel
 * - 409: User is already permanently banned, or other conflict (e.g., trying to timeout a staff)
 * - 422: Invalid user_id, duration out of range, etc.
 */
export async function banUser(
  credentials: TwitchUserCredentials,
  broadcasterUserId: string,
  moderatorUserId: string,
  request: TwitchBanRequest,
): Promise<BanResult> {
  const isPermanent = request.duration === null || request.duration === undefined

  try {
    // Helix reads the ban from a `data` envelope; a permanent ban omits `duration`.
    const body = {
      data: {
        user_id: request.user_id,
        ...(isPermanent ? {} : { duration: request.duration }),
        ...(request.reason ? { reason: request.reason } : {}),
      },
    }

    log.debug('Banning user', {
      broadcasterUserId,
      userId: request.user_id,
      isPermanent,
      duration: request.duration,
    })

    const query = new URLSearchParams({
      broadcaster_id: broadcasterUserId,
      moderator_id: moderatorUserId,
    })
    const res = await fetch(`${TWITCH_HELIX_BASE}/moderation/bans?${query}`, {
      method: 'POST',
      redirect: 'error',
      signal: AbortSignal.timeout(15000),
      headers: {
        Authorization: `Bearer ${credentials.accessToken}`,
        'Client-Id': credentials.clientId,
        'Content-Type': 'application/json',
      },
      body: JSON.stringify(body),
    })

    const data = z
      .union([
        z.object({ error: z.string(), status: z.number(), message: z.string() }),
        z.object({ data: z.array(z.object({ user_id: z.string(), created_at: z.string() })) }),
      ])
      .parse(await res.json())

    if (!res.ok || isHelixError(data)) {
      const error = isHelixError(data)
        ? data
        : { error: 'unknown', status: res.status, message: res.statusText }
      const errorCode = mapHelixError(res.status, error.message)

      log.warn('Ban failed', {
        status: res.status,
        code: errorCode,
        message: error.message,
      })

      throw new ModerationException(errorCode, res.status, `Failed to ban user: ${error.message}`, {
        userId: request.user_id,
        isPermanent,
        duration: request.duration,
      })
    }

    const result = data
    const banData = 'data' in result ? result.data[0] : undefined

    log.info('User banned', {
      userId: request.user_id,
      isPermanent,
      duration: request.duration,
    })

    return {
      platform: 'twitch',
      success: true,
      userId: request.user_id,
      isPermanent,
      durationSeconds: request.duration ?? undefined,
      createdAt: new Date(banData?.created_at ?? Date.now()),
    }
  } catch (error) {
    if (error instanceof ModerationException) {
      return {
        platform: 'twitch',
        success: false,
        userId: request.user_id,
        isPermanent,
        durationSeconds: request.duration ?? undefined,
        createdAt: new Date(),
        error: {
          code: error.code,
          status: error.status,
          message: error.message,
          details: error.details,
        },
      }
    }

    log.error('Unexpected error during ban', { error: String(error) })
    throw error
  }
}

/**
 * Delete a single chat message by ID.
 *
 * @param credentials - Access token with `moderation:manage:messages` scope
 * @param broadcasterUserId - The channel owner ID
 * @param moderatorUserId - The moderator performing the action
 * @param messageId - The message ID to delete
 * @returns DeleteMessageResult with success status
 *
 * Returns 204 No Content on success (no response body).
 * Error cases:
 * - 403: User lacks moderation:manage:messages scope
 * - 404: Message not found
 */
export async function deleteMessage(
  credentials: TwitchUserCredentials,
  broadcasterUserId: string,
  moderatorUserId: string,
  messageId: string,
): Promise<DeleteMessageResult> {
  try {
    log.debug('Deleting message', {
      broadcasterUserId,
      messageId,
    })

    const query = new URLSearchParams({
      broadcaster_id: broadcasterUserId,
      moderator_id: moderatorUserId,
      message_id: messageId,
    })
    const res = await fetch(`${TWITCH_HELIX_BASE}/moderation/chat?${query}`, {
      method: 'DELETE',
      redirect: 'error',
      signal: AbortSignal.timeout(15000),
      headers: {
        Authorization: `Bearer ${credentials.accessToken}`,
        'Client-Id': credentials.clientId,
      },
    })

    if (!res.ok) {
      const errorCode = mapHelixError(res.status, res.statusText)
      log.warn('Delete message failed', {
        status: res.status,
        code: errorCode,
      })

      throw new ModerationException(
        errorCode,
        res.status,
        `Failed to delete message: ${res.statusText}`,
        { messageId },
      )
    }

    log.info('Message deleted', { messageId })

    return {
      platform: 'twitch',
      success: true,
      messageId,
      deletedAt: new Date(),
    }
  } catch (error) {
    if (error instanceof ModerationException) {
      return {
        platform: 'twitch',
        success: false,
        messageId,
        error: {
          code: error.code,
          status: error.status,
          message: error.message,
          details: error.details,
        },
      }
    }

    log.error('Unexpected error during message delete', { error: String(error) })
    throw error
  }
}

/**
 * Check if a user is a moderator in the channel.
 *
 * Note: This only returns users with moderator badge. To check if someone is the broadcaster,
 * you need to compare against the broadcaster_id separately.
 *
 * @param credentials - User token with user:read:moderated_channels for userId
 * @param broadcasterUserId - The channel owner ID
 * @param userId - The user ID to check
 * @returns IsModerator with moderator status
 */
export async function isModerator(
  credentials: TwitchUserCredentials,
  broadcasterUserId: string,
  userId: string,
): Promise<IsModerator> {
  try {
    log.debug('Checking moderator status', {
      broadcasterUserId,
      userId,
    })

    let isMod = false
    let cursor: string | undefined
    do {
      const query = new URLSearchParams({ user_id: userId, first: '100' })
      if (cursor) query.set('after', cursor)
      // Pagination depends on the cursor from the previous response.
      // eslint-disable-next-line no-await-in-loop
      const res = await fetch(`${TWITCH_HELIX_BASE}/moderation/channels?${query}`, {
        headers: {
          Authorization: `Bearer ${credentials.accessToken}`,
          'Client-Id': credentials.clientId,
        },
        signal: AbortSignal.timeout(15000),
        redirect: 'error',
      })
      if (!res.ok) {
        throw new ModerationException(
          mapHelixError(res.status, res.statusText),
          res.status,
          `Failed to check moderated channels: ${res.statusText}`,
          { userId },
        )
      }
      const data = z
        .object({
          data: z.array(z.object({ broadcaster_id: z.string() })),
          pagination: z.object({ cursor: z.string().optional() }).optional(),
        })
        .parse(await res.json())
      isMod = data.data.some((channel) => channel.broadcaster_id === broadcasterUserId)
      if (isMod) break
      const next = data.pagination?.cursor
      if (next === cursor) break
      cursor = next
    } while (cursor)

    log.debug('Moderator status checked', {
      userId,
      isModerator: isMod,
    })

    return {
      platform: 'twitch',
      userId,
      isModerator: isMod,
    }
  } catch (error) {
    if (error instanceof ModerationException) {
      return {
        platform: 'twitch',
        userId,
        isModerator: false,
        error: {
          code: error.code,
          status: error.status,
          message: error.message,
          details: error.details,
        },
      }
    }

    log.error('Unexpected error during moderator check', { error: String(error) })
    throw error
  }
}

/**
 * Map Twitch Helix HTTP status codes and error messages to domain error codes.
 *
 * Reference: https://dev.twitch.tv/docs/api#error-handling
 */
function mapHelixError(status: number, message: string): string {
  switch (status) {
    case 400:
      return message.includes('Invalid') ? 'TWITCH_INVALID_PARAMETER' : 'TWITCH_BAD_REQUEST'
    case 401:
      return 'TWITCH_UNAUTHORIZED'
    case 403:
      return message.includes('moderator')
        ? 'TWITCH_NOT_MODERATOR'
        : 'TWITCH_INSUFFICIENT_PERMISSIONS'
    case 404:
      return 'TWITCH_NOT_FOUND'
    case 409:
      return 'TWITCH_CONFLICT'
    case 422:
      return 'TWITCH_UNPROCESSABLE'
    case 429:
      return 'TWITCH_RATE_LIMITED'
    case 500:
      return 'TWITCH_SERVER_ERROR'
    default:
      return 'TWITCH_UNKNOWN_ERROR'
  }
}
