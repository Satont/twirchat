import { BackendConnection } from '../src/backend-connection'
import { ChatAggregator } from '../src/chat/aggregator'
import { createDesktopApi, type DesktopApiContext } from '../src/gpuix/backend/api'
import { createDesktopEvents } from '../src/gpuix/backend/events'
import { WatchedChannelManager } from '../src/watched-channels/manager'

type FixtureServices = Pick<DesktopApiContext, 'channelActions' | 'twitchHistory' | 'updater'>

export function createDesktopApiFixture(clientSecret: string, services: FixtureServices = {}) {
  return createDesktopApi({
    aggregator: new ChatAggregator(),
    backendConn: new BackendConnection(clientSecret),
    currentStatuses: new Map(),
    events: createDesktopEvents(),
    watchedChannelManager: new WatchedChannelManager(),
    ...services,
    openBrowser() {
      throw new Error('This fixture does not open external applications.')
    },
  })
}
