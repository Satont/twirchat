import { BackendConnection } from '../src/backend-connection'
import { ChatAggregator } from '../src/chat/aggregator'
import { createDesktopApi } from '../src/gpuix/backend/api'
import { createDesktopEvents } from '../src/gpuix/backend/events'
import type { ChannelActions } from '../src/services/channel-actions'
import { WatchedChannelManager } from '../src/watched-channels/manager'

export function createDesktopApiFixture(clientSecret: string, channelActions?: ChannelActions) {
  return createDesktopApi({
    aggregator: new ChatAggregator(),
    backendConn: new BackendConnection(clientSecret),
    currentStatuses: new Map(),
    events: createDesktopEvents(),
    watchedChannelManager: new WatchedChannelManager(),
    channelActions,
    openBrowser() {
      throw new Error('This fixture does not open external applications.')
    },
  })
}
