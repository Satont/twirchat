import { describe, expect, mock, test } from 'bun:test'

import { createModerationService } from '../src/api/moderation/service.ts'
import { literal } from './literal'

const baseInput = literal({
  accessToken: 'token',
  channelSlug: 'streamer',
  platformUserId: '42',
  scopes: [
    'user:read:moderated_channels',
    'moderator:manage:chat_messages',
    'moderator:manage:banned_users',
  ],
})

function createService() {
  const kick = {
    banUser: mock(async () => ({
      createdAt: new Date(),
      isPermanent: false,
      platform: literal('kick'),
      success: true,
      userId: '77',
    })),
    deleteMessage: mock(async () => ({
      messageId: 'message-id',
      platform: literal('kick'),
      success: true,
    })),
  }

  return {
    kick,
    service: createModerationService({
      kick,
      resolveKickBroadcasterUserId: async () => 99,
    }),
  }
}

describe('Kick moderation service', () => {
  test('does not enable a watched Kick rail without both action scopes', async () => {
    const { service } = createService()

    await expect(
      service.getCapabilities({
        ...baseInput,
        platform: 'kick',
        scopes: ['moderation:ban'],
      }),
    ).resolves.toEqual({ canModerate: false })
  })

  test('converts rail seconds to valid Kick minutes and preserves a permanent ban', async () => {
    const { kick, service } = createService()
    const kickInput = {
      accessToken: 'token',
      channelSlug: 'creator',
      platform: literal('kick'),
      platformUserId: '42',
      scopes: ['moderation:chat_message:manage', 'moderation:ban'],
    }

    await service.execute({
      ...kickInput,
      action: 'timeout',
      durationSeconds: 300,
      messageId: 'message-id',
      targetUserId: '77',
    })
    await service.execute({
      ...kickInput,
      action: 'ban',
      messageId: 'message-id',
      targetUserId: '77',
    })

    expect(kick.banUser).toHaveBeenNthCalledWith(1, 'token', {
      broadcaster_user_id: 99,
      duration: 5,
      user_id: 77,
    })
    expect(kick.banUser).toHaveBeenNthCalledWith(2, 'token', {
      broadcaster_user_id: 99,
      user_id: 77,
    })
  })

  test('enforces the inclusive Kick range before sending whole minutes', async () => {
    const { kick, service } = createService()
    const input = literal({
      accessToken: 'token',
      action: 'timeout',
      channelSlug: 'creator',
      platform: 'kick',
      platformUserId: '42',
      scopes: ['moderation:ban'],
      targetUserId: '77',
    })

    await expect(service.execute({ ...input, durationSeconds: 59 })).rejects.toThrow(
      'timeout duration must be at least 60 seconds',
    )
    await expect(service.execute({ ...input, durationSeconds: 604_801 })).rejects.toThrow(
      'timeout duration exceeds the Kick maximum',
    )
    expect(kick.banUser).not.toHaveBeenCalled()

    for (const { durationSeconds, minutes } of [
      { durationSeconds: 60, minutes: 1 },
      { durationSeconds: 61, minutes: 2 },
      { durationSeconds: 604_800, minutes: 10_080 },
    ]) {
      await service.execute({ ...input, durationSeconds })
      expect(kick.banUser).toHaveBeenLastCalledWith('token', {
        broadcaster_user_id: 99,
        user_id: 77,
        duration: minutes,
      })
    }
  })
})
