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
  test('requires both Kick scopes for the rail but only the action scope for a write', async () => {
    const { service, kick } = createService()
    const input = { ...baseInput, platform: literal('kick') }
    const deleteScope = 'moderation:chat_message:manage'
    const banScope = 'moderation:ban'
    const incompleteCapabilities = await Promise.all(
      [[], [deleteScope], [banScope]].map((scopes) =>
        service.getCapabilities({ ...input, scopes }),
      ),
    )
    expect(incompleteCapabilities).toEqual([
      { canModerate: false },
      { canModerate: false },
      { canModerate: false },
    ])
    await expect(
      service.getCapabilities({ ...input, scopes: [deleteScope, banScope] }),
    ).resolves.toEqual({
      canModerate: true,
    })

    const deletion = { ...input, action: literal('delete_message'), messageId: 'message-id' }
    await expect(service.execute({ ...deletion, scopes: [banScope] })).rejects.toThrow(
      'moderation: reconnect kick to grant moderation:chat_message:manage',
    )
    expect(kick.deleteMessage).not.toHaveBeenCalled()
    await service.execute({ ...deletion, scopes: [deleteScope] })
    expect(kick.deleteMessage).toHaveBeenCalledWith('token', 'message-id')
    await expect(
      service.execute({ ...input, action: 'ban', targetUserId: '77', scopes: [deleteScope] }),
    ).rejects.toThrow('moderation: reconnect kick to grant moderation:ban')
    expect(kick.banUser).not.toHaveBeenCalled()
  })

  test('converts rail seconds to valid Kick minutes and preserves a permanent ban', async () => {
    const { kick, service } = createService()
    const kickInput = {
      accessToken: 'token',
      channelSlug: 'creator',
      platform: literal('kick'),
      platformUserId: '42',
      scopes: ['moderation:ban'],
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
