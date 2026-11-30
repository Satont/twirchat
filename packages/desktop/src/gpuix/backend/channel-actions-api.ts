import { t } from '../../i18n'
import type { ChannelActions, PlayerSettings } from '../../services/channel-actions'

export function createChannelActionsApi(actions: ChannelActions | undefined) {
  return {
    async reconnectChat(params: Parameters<ChannelActions['reconnectChat']>[0]): Promise<void> {
      if (!actions) throw new Error(t('runtime.api.reconnectUnavailable'))
      return actions.reconnectChat(params)
    },
    async reloadChatEmotes(
      params: Parameters<ChannelActions['reloadChatEmotes']>[0],
    ): Promise<void> {
      if (!actions) throw new Error(t('runtime.api.emoteReloadUnavailable'))
      return actions.reloadChatEmotes(params)
    },
    async openChannelPlayer(
      params: Parameters<ChannelActions['openChannelPlayer']>[0],
    ): Promise<void> {
      if (!actions) throw new Error(t('runtime.api.channelPlayersUnavailable'))
      return actions.openChannelPlayer(params)
    },
    async getPlayerSettings(): Promise<PlayerSettings> {
      if (!actions) throw new Error(t('runtime.api.playerSettingsUnavailable'))
      return actions.getPlayerSettings()
    },
    async savePlayerSettings({ settings }: { settings: PlayerSettings }): Promise<void> {
      if (!actions) throw new Error(t('runtime.api.playerSettingsUnavailable'))
      return actions.savePlayerSettings(settings)
    },
  }
}

export type ChannelActionsApi = ReturnType<typeof createChannelActionsApi>
