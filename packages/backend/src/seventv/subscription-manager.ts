import type { Platform, BackendToDesktopMessage, SevenTVEmote } from '@twirchat/shared'
import { logger } from '@twirchat/shared/logger'
import { isTwitchUserId } from '@twirchat/shared/twitch-identity'

import { resolveTwitchUserId } from '../api/twitch-users.ts'
import {
  extractEmoteSetMeta,
  type CachedEmoteSet,
  type EmoteSetMeta,
  type SevenTVCache,
} from './cache'
import { sevenTVChannelKey, type SevenTVChannelKey } from './channel-key'
import { getEmoteSetById, getUserByConnection, type SevenTVGraphQLEmoteSet } from './client'
import {
  createSevenTvEmoteFromCatalogItem,
  createSevenTvEmoteFromEventValue,
  removeSetEmote,
  updateSetEmote,
} from './emote'
import type { SevenTVEventClient } from './event-client'
import type { EmoteSetDeleteEvent, UserUpdateEvent, SevenTVEvent } from './event-schemas'

const log = logger('seventv:manager')
const emoteSetEvents: readonly SevenTVEvent['type'][] = ['emote_set.update', 'emote_set.delete']
const userEvents: readonly SevenTVEvent['type'][] = ['user.update']
const BACKFILL_CONCURRENCY = 3
const BACKFILL_REQUEST_TIMEOUT_MS = 10_000

interface SubscriptionRequest {
  platform: Platform
  channelId: string
  platformUserId?: string
}

interface ChannelSubscription {
  readonly key: SevenTVChannelKey
  readonly platform: Platform
  readonly channelId: string
  clients: Set<string>
  meta: EmoteSetMeta
  /** Only retained in-process when SevenTVCache runs without an external store. */
  localEmoteSet: CachedEmoteSet | undefined
  switchRequest: { readonly target: string; readonly controller: AbortController } | undefined
  revision: number
  snapshotVersion: number
}

interface JoinLookups {
  pending: number
  retired?: ChannelSubscription
}

export class SevenTVSubscriptionManager {
  private joinLookups = new Map<SevenTVChannelKey, JoinLookups>()
  private pendingByClient = new Map<string, Map<SevenTVChannelKey, AbortController>>()
  private clientSubscriptions = new Map<string, Set<ChannelSubscription>>()
  private channels = new Map<SevenTVChannelKey, ChannelSubscription>()
  private emoteSetSubscriptions = new Map<string, Set<ChannelSubscription>>()
  private userSubscriptions = new Map<string, Set<ChannelSubscription>>()
  private channelWrites = new Map<SevenTVChannelKey, Promise<void>>()

  private backfillController: AbortController | undefined
  private backfillRunning = false

  constructor(
    private readonly eventClient: SevenTVEventClient,
    private readonly cache: SevenTVCache,
    private readonly sendToClient: (clientSecret: string, message: BackendToDesktopMessage) => void,
  ) {
    eventClient.onEvent = (event) => this.handleEvent(event)
    eventClient.onConnected = (reconnected) => {
      if (!reconnected) return
      this.backfillController?.abort()
      this.backfillController = new AbortController()
      this.startBackfill()
    }
    eventClient.onDisconnected = () => {
      this.backfillController?.abort()
      this.backfillController = undefined
    }
  }

  private enqueueChannelWrite(channelKey: SevenTVChannelKey, task: () => Promise<void>): void {
    const previous = this.channelWrites.get(channelKey) ?? Promise.resolve()
    const next = previous
      .then(task)
      .catch((error: unknown) => {
        log.warn('7TV Redis cache write failed', { channelKey, error: String(error) })
      })
      .finally(() => {
        if (this.channelWrites.get(channelKey) === next) {
          this.channelWrites.delete(channelKey)
        }
      })
    this.channelWrites.set(channelKey, next)
  }

  private async awaitChannelWrites(channelKey: SevenTVChannelKey): Promise<void> {
    const pending = this.channelWrites.get(channelKey)
    if (pending) await pending
  }

  async flushPendingWrites(): Promise<void> {
    await Promise.all(this.channelWrites.values())
  }

  private startBackfill(): void {
    if (this.backfillRunning || !this.backfillController) return
    this.backfillRunning = true
    const controller = this.backfillController
    const channels = [...this.channels.values()]
    const iterator = channels.values()
    const worker = async () => {
      for (const channel of iterator) {
        if (controller.signal.aborted) return
        // eslint-disable-next-line no-await-in-loop -- Each worker owns one request slot.
        await this.reconcileChannel(channel, controller.signal)
      }
    }
    void Promise.all(
      Array.from({ length: Math.min(channels.length, BACKFILL_CONCURRENCY) }, worker),
    )
      .finally(() => {
        this.backfillRunning = false
        if (this.backfillController === controller) this.backfillController = undefined
        this.startBackfill()
      })
      .catch((error: unknown) =>
        log.error('7TV reconnect reconciliation failed', { error: String(error) }),
      )
  }

  private async reconcileChannel(channel: ChannelSubscription, signal: AbortSignal): Promise<void> {
    const isCurrent = () =>
      !signal.aborted && this.channels.get(channel.key) === channel && !channel.switchRequest
    const budget = AbortSignal.any([signal, AbortSignal.timeout(BACKFILL_REQUEST_TIMEOUT_MS)])
    try {
      // If a dispatch wins the race, take one more snapshot without overwriting it.
      for (let attempt = 0; attempt < 2; attempt++) {
        if (!isCurrent()) return
        const revision = channel.revision
        // eslint-disable-next-line no-await-in-loop -- Retry only after the first read settles.
        const fetched = await this.fetchEmoteSet(
          channel.key,
          {
            channelId: channel.channelId,
            platform: channel.platform,
            platformUserId: channel.meta.platformUserId,
          },
          budget,
        )
        budget.throwIfAborted()
        if (!isCurrent() || !fetched) return
        if (channel.revision !== revision) continue
        this.publishSnapshot(channel, fetched)
        return
      }
    } catch (error) {
      if (isCurrent())
        log.warn('7TV reconnect snapshot unavailable', {
          channelKey: channel.key,
          error: String(error),
        })
    }
  }

  async subscribeClient(
    clientSecret: string,
    subscriptions: readonly SubscriptionRequest[],
    isCurrent: () => boolean,
  ): Promise<void> {
    if (!isCurrent() || subscriptions.length === 0) return
    const pending =
      this.pendingByClient.get(clientSecret) ?? new Map<SevenTVChannelKey, AbortController>()
    this.pendingByClient.set(clientSecret, pending)
    const reservations = new Map<SevenTVChannelKey, AbortController>()
    const superseded = new Set<AbortController>()
    // Reserve the whole batch before any lookup yields to a later command.
    const batch = subscriptions.map(({ platform, channelId, platformUserId }) => {
      const key = sevenTVChannelKey(platform, channelId)
      let reservation = reservations.get(key)
      if (!reservation) {
        const previous = pending.get(key)
        if (previous) superseded.add(previous)
        reservation = new AbortController()
        reservations.set(key, reservation)
        pending.set(key, reservation)
      }
      return { key, reservation, subscription: { channelId, platform, platformUserId } }
    })
    try {
      for (const previous of superseded) previous.abort()
      for (const { key, subscription, reservation } of batch) {
        if (!isCurrent()) break
        const isPending = () =>
          isCurrent() && this.pendingByClient.get(clientSecret)?.get(key) === reservation
        if (isPending())
          await this.subscribeChannel(
            clientSecret,
            key,
            subscription,
            isPending,
            reservation.signal,
          )
      }
    } finally {
      for (const [key, reservation] of reservations) {
        if (pending.get(key) === reservation) pending.delete(key)
      }
      if (pending.size === 0 && this.pendingByClient.get(clientSecret) === pending)
        this.pendingByClient.delete(clientSecret)
    }
  }

  private async subscribeChannel(
    clientSecret: string,
    channelKey: SevenTVChannelKey,
    subscription: SubscriptionRequest,
    isCurrent: () => boolean,
    signal: AbortSignal,
  ): Promise<void> {
    if (!isCurrent()) return
    log.info('Subscribing client to channel', {
      channelKey,
      clientSecret: clientSecret.slice(0, 8),
    })
    if (this.cache.usesExternalStore) {
      await this.subscribeChannelWithStore(
        clientSecret,
        channelKey,
        subscription,
        isCurrent,
        signal,
      )
      return
    }
    await this.subscribeChannelInMemory(clientSecret, channelKey, subscription, isCurrent, signal)
  }

  private async subscribeChannelInMemory(
    clientSecret: string,
    channelKey: SevenTVChannelKey,
    subscription: SubscriptionRequest,
    isCurrent: () => boolean,
    signal: AbortSignal,
  ): Promise<void> {
    const { platform, channelId } = subscription
    const active = this.channels.get(channelKey)
    if (active?.clients.has(clientSecret)) return
    if (active && (active.switchRequest || !this.cache.isExpired(channelKey))) {
      this.attachClientInMemory(clientSecret, active)
      return
    }
    const cached = this.cache.get(channelKey)
    let emoteSet = cached
    if (!cached || this.cache.isExpired(channelKey)) {
      const cohort: JoinLookups = this.joinLookups.get(channelKey) ?? { pending: 0 }
      cohort.pending++
      this.joinLookups.set(channelKey, cohort)
      const baseline = active ?? cohort.retired
      const revision = baseline?.revision
      const snapshot = baseline?.localEmoteSet
      const newerRetiredSnapshot = () => {
        const retired = cohort.retired
        if (retired && (retired.localEmoteSet !== snapshot || retired.revision !== revision))
          return retired.localEmoteSet
        return undefined
      }
      try {
        const fetched = await this.fetchEmoteSet(channelKey, subscription, signal)
        if (!isCurrent()) return
        const current = this.channels.get(channelKey)
        if (current) {
          if (
            fetched &&
            current === active &&
            current.revision === revision &&
            !current.switchRequest
          ) {
            this.publishSnapshot(current, fetched)
          }
          this.attachClientInMemory(clientSecret, current)
          return
        }
        const latest = this.cache.get(channelKey)
        emoteSet =
          newerRetiredSnapshot() ??
          (latest && latest !== cached && !this.cache.isExpired(channelKey)
            ? latest
            : (fetched ?? latest ?? baseline?.localEmoteSet))
        // A fresh channel with no set does not consume a user subscription slot.
        if (emoteSet === fetched && fetched?.id === null && !cached && !active) return
        if (fetched && emoteSet === fetched) this.cache.set(channelKey, fetched)
      } catch (error) {
        if (!isCurrent()) return
        const current = this.channels.get(channelKey)
        if (current) {
          this.attachClientInMemory(clientSecret, current)
          return
        }
        log.error('Failed to fetch emote set', { channelId, channelKey, error: String(error) })
        const latest = this.cache.get(channelKey)
        emoteSet = newerRetiredSnapshot() ?? latest
        if (!latest || this.cache.isExpired(channelKey)) {
          const fallback = emoteSet ?? cached
          if (fallback)
            this.sendEmotesToClient(
              clientSecret,
              platform,
              channelId,
              Array.from(fallback.emotes.values()),
            )
          return
        }
      } finally {
        if (--cohort.pending === 0) this.joinLookups.delete(channelKey)
      }
    }
    if (!emoteSet) {
      log.error('No emote set found after fetch', { channelKey })
      return
    }
    const retired = this.joinLookups.get(channelKey)?.retired
    const channel: ChannelSubscription = {
      channelId,
      clients: new Set(),
      key: channelKey,
      localEmoteSet: emoteSet,
      meta: extractEmoteSetMeta(emoteSet),
      platform,
      revision: retired?.localEmoteSet === emoteSet ? retired.revision : 0,
      snapshotVersion: retired?.localEmoteSet === emoteSet ? retired.snapshotVersion : 0,
      switchRequest: undefined,
    }
    this.channels.set(channelKey, channel)
    if (emoteSet.id !== null)
      this.retain(this.emoteSetSubscriptions, emoteSet.id, channel, emoteSetEvents)
    if (emoteSet.userId) this.retain(this.userSubscriptions, emoteSet.userId, channel, userEvents)
    this.attachClientInMemory(clientSecret, channel)
  }

  private async subscribeChannelWithStore(
    clientSecret: string,
    channelKey: SevenTVChannelKey,
    subscription: SubscriptionRequest,
    isCurrent: () => boolean,
    signal: AbortSignal,
  ): Promise<void> {
    const { platform, channelId } = subscription
    const active = this.channels.get(channelKey)
    if (active?.clients.has(clientSecret)) return
    if (active?.switchRequest) {
      await this.attachClientFromStore(clientSecret, active)
      return
    }

    await this.awaitChannelWrites(channelKey)
    if (!isCurrent()) return
    const loaded = await this.cache.loadMeta(channelKey)
    if (!isCurrent()) return

    const activeAfterLoad = this.channels.get(channelKey)
    if (activeAfterLoad?.clients.has(clientSecret)) return
    if (activeAfterLoad && (activeAfterLoad.switchRequest || (loaded && !loaded.expired))) {
      await this.attachClientFromStore(clientSecret, activeAfterLoad)
      return
    }

    let meta: EmoteSetMeta | undefined = loaded?.meta
    let initialEmotes: SevenTVEmote[] | undefined
    let shouldPersist: CachedEmoteSet | undefined
    let matchedRetired: ChannelSubscription | undefined

    if (!loaded || loaded.expired) {
      const cohort: JoinLookups = this.joinLookups.get(channelKey) ?? { pending: 0 }
      cohort.pending++
      this.joinLookups.set(channelKey, cohort)
      const baseline = activeAfterLoad ?? cohort.retired
      const revision = baseline?.revision
      const snapshotVersion = baseline?.snapshotVersion
      const newerRetired = () => {
        const retired = cohort.retired
        if (
          retired &&
          (retired.snapshotVersion !== snapshotVersion || retired.revision !== revision)
        ) {
          return retired
        }
        return undefined
      }
      try {
        const fetched = await this.fetchEmoteSet(channelKey, subscription, signal)
        if (!isCurrent()) return
        const current = this.channels.get(channelKey)
        if (current) {
          if (
            fetched &&
            current === activeAfterLoad &&
            current.revision === revision &&
            !current.switchRequest
          ) {
            this.publishSnapshot(current, fetched)
            await this.attachClientFromStore(
              clientSecret,
              current,
              Array.from(fetched.emotes.values()),
            )
            await this.awaitChannelWrites(channelKey)
          } else {
            await this.attachClientFromStore(clientSecret, current)
          }
          return
        }
        const retiredNow = newerRetired()
        const latest = retiredNow ? undefined : await this.cache.loadMeta(channelKey)
        if (!isCurrent()) return
        const currentAfterLatest = this.channels.get(channelKey)
        if (currentAfterLatest) {
          await this.attachClientFromStore(clientSecret, currentAfterLatest)
          return
        }
        if (retiredNow) {
          meta = retiredNow.meta
          matchedRetired = retiredNow
        } else if (latest && !latest.expired) {
          meta = latest.meta
        } else if (fetched) {
          // A fresh channel with no set does not consume a user subscription slot.
          if (fetched.id === null && !loaded && !activeAfterLoad) return
          meta = extractEmoteSetMeta(fetched)
          initialEmotes = Array.from(fetched.emotes.values())
          shouldPersist = fetched
        } else {
          meta = latest?.meta ?? baseline?.meta
        }
      } catch (error) {
        if (!isCurrent()) return
        const current = this.channels.get(channelKey)
        if (current) {
          await this.attachClientFromStore(clientSecret, current)
          return
        }
        log.error('Failed to fetch emote set', { channelId, channelKey, error: String(error) })
        const retiredNow = newerRetired()
        const latest = await this.cache.loadMeta(channelKey)
        if (!isCurrent()) return
        const currentAfterLatest = this.channels.get(channelKey)
        if (currentAfterLatest) {
          await this.attachClientFromStore(clientSecret, currentAfterLatest)
          return
        }
        meta = retiredNow?.meta ?? latest?.meta
        if (!latest || latest.expired) {
          const fallbackMeta = meta ?? loaded?.meta
          if (fallbackMeta) {
            const fallbackEmotes =
              fallbackMeta.id === null ? [] : await this.cache.loadEmotes(channelKey)
            if (isCurrent() && fallbackEmotes !== null) {
              this.sendEmotesToClient(clientSecret, platform, channelId, fallbackEmotes)
            }
          }
          return
        }
      } finally {
        if (--cohort.pending === 0) this.joinLookups.delete(channelKey)
      }
    }

    if (!meta) {
      log.error('No emote set found after fetch', { channelKey })
      return
    }

    if (shouldPersist) {
      const snapshotToSave = shouldPersist
      this.enqueueChannelWrite(channelKey, () =>
        this.cache.saveSnapshot(channelKey, snapshotToSave),
      )
    }

    const retired = matchedRetired ?? this.joinLookups.get(channelKey)?.retired
    const channel: ChannelSubscription = {
      channelId,
      clients: new Set(),
      key: channelKey,
      localEmoteSet: undefined,
      meta,
      platform,
      revision: retired ? retired.revision : 0,
      snapshotVersion: retired ? retired.snapshotVersion : 0,
      switchRequest: undefined,
    }
    this.channels.set(channelKey, channel)
    if (meta.id !== null) this.retain(this.emoteSetSubscriptions, meta.id, channel, emoteSetEvents)
    if (meta.userId) this.retain(this.userSubscriptions, meta.userId, channel, userEvents)
    await this.attachClientFromStore(clientSecret, channel, initialEmotes)
    if (shouldPersist) await this.awaitChannelWrites(channelKey)
  }

  unsubscribeClient(clientSecret: string, platform: Platform, channelId: string): void {
    const channelKey = sevenTVChannelKey(platform, channelId)
    const pending = this.pendingByClient.get(clientSecret)
    const reservation = pending?.get(channelKey)
    pending?.delete(channelKey)
    if (pending?.size === 0) this.pendingByClient.delete(clientSecret)
    log.info('Unsubscribing client from channel', {
      channelKey,
      clientSecret: clientSecret.slice(0, 8),
    })

    const channel = this.channels.get(channelKey)
    if (channel) this.detachClient(clientSecret, channel)
    reservation?.abort()
  }

  cancelPendingClient(clientSecret: string): void {
    const pending = this.pendingByClient.get(clientSecret)
    this.pendingByClient.delete(clientSecret)
    for (const reservation of pending?.values() ?? []) reservation.abort()
  }

  cleanupClient(clientSecret: string): void {
    this.cancelPendingClient(clientSecret)
    for (const channel of this.clientSubscriptions.get(clientSecret) ?? [])
      this.detachClient(clientSecret, channel)
  }

  private registerClientOnChannel(client: string, channel: ChannelSubscription): boolean {
    if (channel.clients.has(client)) return false
    channel.clients.add(client)
    let subscriptions = this.clientSubscriptions.get(client)
    if (!subscriptions) {
      subscriptions = new Set()
      this.clientSubscriptions.set(client, subscriptions)
    }
    subscriptions.add(channel)
    return true
  }

  private attachClientInMemory(client: string, channel: ChannelSubscription): void {
    if (!this.registerClientOnChannel(client, channel)) return
    const emotes = channel.localEmoteSet ? Array.from(channel.localEmoteSet.emotes.values()) : []
    this.sendEmotesToClient(client, channel.platform, channel.channelId, emotes)
  }

  private async attachClientFromStore(
    client: string,
    channel: ChannelSubscription,
    initialEmotes?: SevenTVEmote[],
  ): Promise<void> {
    if (!this.registerClientOnChannel(client, channel)) return
    if (initialEmotes !== undefined) {
      this.sendEmotesToClient(client, channel.platform, channel.channelId, initialEmotes)
      return
    }
    if (channel.meta.id === null) {
      this.sendEmotesToClient(client, channel.platform, channel.channelId, [])
      return
    }

    const pendingWrite = this.channelWrites.get(channel.key)
    if (pendingWrite) await pendingWrite
    if (!channel.clients.has(client) || this.channels.get(channel.key) !== channel) return

    const emotes = await this.cache.loadEmotes(channel.key)
    if (!channel.clients.has(client) || this.channels.get(channel.key) !== channel) return
    if (emotes !== null) {
      this.sendEmotesToClient(client, channel.platform, channel.channelId, emotes)
      return
    }

    // Redis temporarily unavailable: fail open by fetching directly from 7TV for this client.
    try {
      const fetched = await this.fetchEmoteSet(
        channel.key,
        {
          channelId: channel.channelId,
          platform: channel.platform,
          platformUserId: channel.meta.platformUserId,
        },
        AbortSignal.timeout(BACKFILL_REQUEST_TIMEOUT_MS),
      )
      if (!channel.clients.has(client) || this.channels.get(channel.key) !== channel) return
      if (fetched) {
        this.enqueueChannelWrite(channel.key, () => this.cache.saveSnapshot(channel.key, fetched))
        this.sendEmotesToClient(
          client,
          channel.platform,
          channel.channelId,
          Array.from(fetched.emotes.values()),
        )
      }
    } catch (error) {
      log.warn('7TV Redis fallback fetch failed', {
        channelKey: channel.key,
        error: String(error),
      })
    }
  }

  private detachClient(client: string, channel: ChannelSubscription): void {
    if (!channel.clients.delete(client)) return
    const subscriptions = this.clientSubscriptions.get(client)
    subscriptions?.delete(channel)
    if (subscriptions?.size === 0) this.clientSubscriptions.delete(client)
    if (channel.clients.size !== 0) return
    const lookups = this.joinLookups.get(channel.key)
    if (lookups) lookups.retired = channel
    this.channels.delete(channel.key)
    const request = channel.switchRequest
    channel.switchRequest = undefined
    if (channel.meta.id !== null)
      this.release(this.emoteSetSubscriptions, channel.meta.id, channel, emoteSetEvents)
    if (channel.meta.userId)
      this.release(this.userSubscriptions, channel.meta.userId, channel, userEvents)
    request?.controller.abort()
  }

  private async fetchEmoteSet(
    channelKey: SevenTVChannelKey,
    { platform, channelId, platformUserId }: SubscriptionRequest,
    signal: AbortSignal,
  ): Promise<CachedEmoteSet | null> {
    log.info('Fetching emote set from 7TV', { channelKey })

    // Convert platform to 7TV Platform enum
    if (platform === 'youtube') return null
    const sevenTVPlatform = platform === 'twitch' ? 'TWITCH' : 'KICK'

    let sevenTVPlatformId = channelId
    if (platform === 'twitch') {
      const twitchIdentifier = isTwitchUserId(platformUserId) ? platformUserId : channelId
      const resolvedPlatformId = await resolveTwitchUserId(twitchIdentifier, signal)
      if (!resolvedPlatformId) {
        throw new Error(`Twitch user not found for identifier: ${twitchIdentifier}`)
      }

      sevenTVPlatformId = resolvedPlatformId
      log.info('Resolved Twitch user for 7TV lookup', {
        channelId,
        channelKey,
        platformUserId,
        sevenTVPlatformId,
      })
    }

    signal.throwIfAborted()
    const user = await getUserByConnection(sevenTVPlatform, sevenTVPlatformId, signal)
    if (!user) {
      throw new Error(`User not found on 7TV for ${platform}:${sevenTVPlatformId}`)
    }

    const emoteSet = user.activeEmoteSet
    if (emoteSet === undefined) {
      throw new Error('No active emote set found')
    }

    return this.createSnapshot(emoteSet, {
      platformUserId: sevenTVPlatformId,
      userId: user.id,
    })
  }

  private createSnapshot(
    emoteSet: SevenTVGraphQLEmoteSet,
    identity: Pick<CachedEmoteSet, 'userId' | 'platformUserId'>,
  ): CachedEmoteSet & { id: string }
  private createSnapshot(
    emoteSet: SevenTVGraphQLEmoteSet | null,
    identity: Pick<CachedEmoteSet, 'userId' | 'platformUserId'>,
  ): CachedEmoteSet
  private createSnapshot(
    emoteSet: SevenTVGraphQLEmoteSet | null,
    { userId, platformUserId }: Pick<CachedEmoteSet, 'userId' | 'platformUserId'>,
  ): CachedEmoteSet {
    const emotes = new Map<string, SevenTVEmote>()

    for (const item of emoteSet?.emotes.items ?? []) {
      emotes.set(item.alias, createSevenTvEmoteFromCatalogItem(item))
    }

    return {
      emotes,
      ...(emoteSet ? { id: emoteSet.id, name: emoteSet.name } : { id: null, name: null }),
      platformUserId,
      userId,
    }
  }

  private async fetchEmoteSetById(
    id: string,
    channel: ChannelSubscription,
    signal: AbortSignal,
  ): Promise<CachedEmoteSet & { id: string }> {
    const emoteSet = await getEmoteSetById(id, signal)
    signal.throwIfAborted()
    if (!emoteSet) throw new Error(`Emote set ${id} not found on 7TV`)
    return this.createSnapshot(emoteSet, channel.meta)
  }

  private retain(
    index: Map<string, Set<ChannelSubscription>>,
    id: string,
    channel: ChannelSubscription,
    events: readonly SevenTVEvent['type'][],
  ): void {
    const existing = index.get(id)
    if (existing) {
      existing.add(channel)
      return
    }
    index.set(id, new Set([channel]))
    for (const type of events) this.eventClient.subscribe(type, id)
    if (!this.eventClient.isConnected) {
      this.eventClient
        .connect()
        .catch((error: unknown) => log.error('Connection failed', { error: String(error) }))
    }
  }

  private release(
    index: Map<string, Set<ChannelSubscription>>,
    id: string,
    channel: ChannelSubscription,
    events: readonly SevenTVEvent['type'][],
  ): void {
    const channels = index.get(id)
    if (!channels?.delete(channel) || channels.size !== 0) return
    index.delete(id)
    for (const type of events) this.eventClient.unsubscribe(type, id)
  }

  private handleEvent(event: SevenTVEvent): void {
    log.info('handleEvent called', { eventType: event.type, hasBody: Boolean(event.body) })

    if (event.type === 'user.update') {
      this.handleUserUpdateEvent(event.body).catch((error: unknown) =>
        log.error('User update failed', { error: String(error) }),
      )
      return
    }

    if (event.type === 'emote_set.delete') {
      this.handleEmoteSetDeleteEvent(event.body)
      return
    }

    if (event.type !== 'emote_set.update') {
      return
    }

    const body = event.body
    const emoteSetSub = this.emoteSetSubscriptions.get(body.id)

    if (!emoteSetSub) {
      log.debug('Received event for unknown emote set', {
        emoteSetId: body.id,
      })
      return
    }

    log.info('Received emote set update', {
      emoteSetId: body.id,
      pulled: body.pulled?.length ?? 0,
      pushed: body.pushed?.length ?? 0,
      updated: body.updated?.length ?? 0,
    })

    const actorName = body.actor?.display_name ?? body.actor?.username
    for (const push of body.pushed ?? []) {
      if (push.key === 'emotes') {
        const emote = createSevenTvEmoteFromEventValue(push.value)

        log.info('7TV emote ADDED', {
          alias: emote.alias,
          emoteId: emote.id,
          emoteSetId: body.id,
          name: emote.name,
        })

        for (const channel of emoteSetSub) {
          const { platform, channelId } = channel
          channel.revision++
          if (channel.localEmoteSet) {
            channel.localEmoteSet.emotes.set(emote.alias, { ...emote })
          } else if (this.cache.usesExternalStore) {
            this.enqueueChannelWrite(channel.key, () => this.cache.upsertEmote(channel.key, emote))
          }

          this.broadcastToChannel(channel, {
            channelId,
            emote,
            platform,
            type: 'seventv_emote_added',
          })

          this.broadcastToChannel(channel, {
            action: 'added',
            actorName,
            channelId,
            emote,
            platform,
            type: 'seventv_system_message',
          })
        }
      }
    }

    for (const pull of body.pulled ?? []) {
      if (pull.key === 'emotes') {
        const emote = createSevenTvEmoteFromEventValue(pull.old_value)

        log.info('7TV emote REMOVED', {
          alias: emote.alias,
          emoteId: emote.id,
          emoteSetId: body.id,
          name: emote.name,
        })

        for (const channel of emoteSetSub) {
          const { platform, channelId } = channel
          channel.revision++
          if (channel.localEmoteSet) {
            removeSetEmote(channel.localEmoteSet.emotes, emote.id)
          } else if (this.cache.usesExternalStore) {
            this.enqueueChannelWrite(channel.key, () =>
              this.cache.removeEmote(channel.key, emote.id),
            )
          }

          this.broadcastToChannel(channel, {
            channelId,
            emoteId: emote.id,
            platform,
            type: 'seventv_emote_removed',
          })

          this.broadcastToChannel(channel, {
            action: 'removed',
            actorName,
            channelId,
            emote,
            platform,
            type: 'seventv_system_message',
          })
        }
      }
    }

    for (const update of body.updated ?? []) {
      if (update.kind === 'field' && update.key === 'name' && typeof update.value === 'string') {
        const newName = update.value
        const oldName = typeof update.old_value === 'string' ? update.old_value : ''

        log.info('7TV emote set RENAMED', {
          emoteSetId: body.id,
          newName,
          oldName,
        })

        for (const channel of emoteSetSub) {
          if (channel.meta.id === null || channel.meta.id !== body.id) continue
          const { platform, channelId } = channel
          channel.revision++
          channel.meta = { ...channel.meta, name: newName }
          if (channel.localEmoteSet && channel.localEmoteSet.id !== null) {
            channel.localEmoteSet.name = newName
          } else if (this.cache.usesExternalStore) {
            this.enqueueChannelWrite(channel.key, () => this.cache.renameSet(channel.key, newName))
          }

          this.broadcastToChannel(channel, {
            action: 'set_renamed',
            channelId,
            newName,
            oldName,
            platform,
            type: 'seventv_system_message',
          })
        }
      }

      if (update.kind === 'emote') {
        const newValue = update.value
        const oldValue = update.old_value

        log.info('7TV emote UPDATED', {
          emoteId: newValue.id,
          emoteSetId: body.id,
          newAlias: newValue.name,
          oldAlias: oldValue.name,
        })

        for (const channel of emoteSetSub) {
          const { platform, channelId } = channel
          channel.revision++
          const fallbackEmote = createSevenTvEmoteFromEventValue(newValue)
          let emoteForMessage: SevenTVEmote
          if (channel.localEmoteSet) {
            emoteForMessage =
              updateSetEmote(channel.localEmoteSet.emotes, newValue.id, { alias: newValue.name }) ??
              fallbackEmote
          } else {
            emoteForMessage = fallbackEmote
            if (this.cache.usesExternalStore) {
              this.enqueueChannelWrite(channel.key, async () => {
                await this.cache.renameEmote(channel.key, newValue.id, newValue.name, fallbackEmote)
              })
            }
          }

          this.broadcastToChannel(channel, {
            alias: newValue.name,
            channelId,
            emoteId: newValue.id,
            platform,
            type: 'seventv_emote_updated',
          })

          this.broadcastToChannel(channel, {
            action: 'updated',
            channelId,
            emote: emoteForMessage,
            oldAlias: oldValue.name,
            platform,
            type: 'seventv_system_message',
          })
        }
      }
    }
  }

  private handleEmoteSetDeleteEvent(body: EmoteSetDeleteEvent): void {
    const emoteSetSub = this.emoteSetSubscriptions.get(body.id)
    if (!emoteSetSub) {
      log.debug('Received delete event for unknown emote set', { emoteSetId: body.id })
      return
    }

    log.info('7TV emote set DELETED', { emoteSetId: body.id })

    for (const channel of emoteSetSub) {
      const { platform, channelId } = channel
      channel.revision++
      const setName = channel.meta.name
      if (setName === null) continue

      this.broadcastToChannel(channel, {
        action: 'set_deleted',
        channelId,
        platform,
        setName,
        type: 'seventv_system_message',
      })
    }
  }

  private async handleUserUpdateEvent({ id, activeSetId }: UserUpdateEvent): Promise<void> {
    if (activeSetId === undefined) return
    const channels = this.userSubscriptions.get(id)
    if (!channels) return
    await Promise.all([...channels].map((channel) => this.switchEmoteSet(channel, activeSetId)))
  }

  private async switchEmoteSet(channel: ChannelSubscription, id: string): Promise<void> {
    const previous = channel.switchRequest
    if (previous?.target === id || this.channels.get(channel.key) !== channel) return
    const request =
      channel.meta.id === id ? undefined : { controller: new AbortController(), target: id }
    channel.revision++
    channel.switchRequest = request
    previous?.controller.abort()
    if (!request || channel.switchRequest !== request) return
    const { key, platform, channelId } = channel
    let emoteSet: Awaited<ReturnType<SevenTVSubscriptionManager['fetchEmoteSetById']>>
    try {
      emoteSet = await this.fetchEmoteSetById(id, channel, request.controller.signal)
    } catch (error) {
      if (channel.switchRequest !== request) return
      channel.switchRequest = undefined
      log.error('Failed to fetch new emote set after active set change', {
        channelKey: key,
        error: String(error),
      })
      return
    }
    if (this.channels.get(key) !== channel || channel.switchRequest !== request) return
    channel.switchRequest = undefined
    this.publishSnapshot(channel, emoteSet)
    this.broadcastToChannel(channel, {
      action: 'set_changed',
      channelId,
      platform,
      setName: emoteSet.name,
      type: 'seventv_system_message',
    })
  }

  private publishSnapshot(channel: ChannelSubscription, emoteSet: CachedEmoteSet): void {
    this.replaceSnapshot(channel, emoteSet)
    const emotes = Array.from(emoteSet.emotes.values())
    for (const client of channel.clients)
      this.sendEmotesToClient(client, channel.platform, channel.channelId, emotes)
  }

  private replaceSnapshot(channel: ChannelSubscription, emoteSet: CachedEmoteSet): void {
    const previous = channel.meta
    channel.revision++
    channel.snapshotVersion++
    channel.meta = extractEmoteSetMeta(emoteSet)
    if (this.cache.usesExternalStore) {
      channel.localEmoteSet = undefined
      this.enqueueChannelWrite(channel.key, () => this.cache.saveSnapshot(channel.key, emoteSet))
    } else {
      channel.localEmoteSet = emoteSet
      this.cache.set(channel.key, emoteSet)
    }
    if (previous.id !== emoteSet.id) {
      if (previous.id !== null)
        this.release(this.emoteSetSubscriptions, previous.id, channel, emoteSetEvents)
      if (emoteSet.id !== null)
        this.retain(this.emoteSetSubscriptions, emoteSet.id, channel, emoteSetEvents)
    }
    if (previous.userId !== emoteSet.userId) {
      if (previous.userId)
        this.release(this.userSubscriptions, previous.userId, channel, userEvents)
      if (emoteSet.userId) this.retain(this.userSubscriptions, emoteSet.userId, channel, userEvents)
    }
  }

  private sendEmotesToClient(
    clientSecret: string,
    platform: Platform,
    channelId: string,
    emotes: SevenTVEmote[],
  ): void {
    this.sendToClient(clientSecret, {
      channelId,
      emotes,
      platform,
      type: 'seventv_emote_set',
    })
  }

  private broadcastToChannel(channel: ChannelSubscription, message: BackendToDesktopMessage): void {
    for (const client of channel.clients) this.sendToClient(client, message)
  }

  getStats(): {
    connectedClients: number
    emoteSetSubscriptions: number
    eventClientConnected: boolean
  } {
    return {
      connectedClients: this.clientSubscriptions.size,
      emoteSetSubscriptions: this.emoteSetSubscriptions.size,
      eventClientConnected: this.eventClient.isConnected,
    }
  }
}
