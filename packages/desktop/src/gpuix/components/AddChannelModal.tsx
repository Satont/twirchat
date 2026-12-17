import type { WatchedPaneSource } from '@twirchat/shared/types'
import { useState } from 'react'

import type { WatchedPlatform } from '../../watched-channels/plugin-channel-types'
import { usePopupContextId } from '../hooks/use-popup-hotkeys'
import { useT } from '../hooks/use-translation'
/**
 * Add-channel modal — Modal wrapper around AddChannelForm
 * (port of AddChannelModal.vue).
 */
import { useTheme } from '../theme-context'
import { AddChannelForm } from './AddChannelForm'
import { FeedSourcesModal } from './FeedSourcesModal'
import { Icon } from './ui'
import { ActionButton } from './ui/Forms/Form'
import { Modal } from './ui/Modals/Modal'
import { Text } from './ui/Texts/Text'

export function AddChannelModal({
  onConfirm,
  onCreateFeed,
  onCancel,
}: {
  onConfirm: (platform: WatchedPlatform, channelSlug: string) => void
  onCreateFeed: (sources: WatchedPaneSource[]) => Promise<unknown>
  onCancel: () => void
}) {
  const theme = useTheme()
  const { t } = useT()
  const popupContextId = usePopupContextId('add-channel')
  const [creatingFeed, setCreatingFeed] = useState(false)
  if (creatingFeed) return <FeedSourcesModal onSave={onCreateFeed} onClose={onCancel} />

  return (
    <Modal hotkeyContextId={popupContextId} width={340} onClose={onCancel}>
      <div style={{ padding: 18, display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 3 }}>
          <div
            style={{
              display: 'flex',
              flexDirection: 'row',
              justifyContent: 'center',
              alignItems: 'center',
              gap: 4,
              padding: 2,
            }}
          >
            <Icon size={14} name="users" color={theme.text} />
            <Text style={{ fontSize: 15, fontWeight: 800, color: theme.text }}>
              {t('app.addChannel.title').toUpperCase()}
            </Text>
          </div>
          <Text style={{ fontSize: 12, color: theme.text2, textDecoration: 'underline' }}>
            {t('app.addChannel.subtitle')}
          </Text>
        </div>
        <AddChannelForm
          popup
          popupContextId={popupContextId}
          onCancel={onCancel}
          onConfirm={(platform, slug) => {
            onConfirm(platform, slug)
          }}
        />
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            justifyContent: 'flex-start',
            paddingTop: 8,
            borderTopWidth: 1,
            borderColor: theme.border,
          }}
        >
          <ActionButton
            testId="add-channel-create-feed"
            onClick={() => setCreatingFeed(true)}
            style={{
              width: '100%',
              justifyContent: 'center',
              focusVisible: { outlineWidth: 1, outlineColor: theme.link },
            }}
          >
            {t('app.feed.createTitle')}
          </ActionButton>
        </div>
      </div>
    </Modal>
  )
}
