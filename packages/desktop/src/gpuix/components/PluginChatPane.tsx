import { useGpuixRequired, type PublicInstance } from '@gpuix/react'
import { DEFAULT_SETTINGS } from '@twirchat/shared/types'
import { memo, useEffect, useRef, useState, type ReactNode } from 'react'

import { type MessageKey } from '../../i18n'
import { sanitizeDisplayText } from '../../views/shared/utils/display-text'
import type { PluginWatchedChannel } from '../../watched-channels/plugin-channel-types'
import type {
  PluginChannelMessage,
  PluginChannelSnapshot,
} from '../../watched-channels/plugin-channels'
import { useBackend } from '../backend-context'
import { parsePluginCommand } from '../commands'
import { runUiTask } from '../hooks/run-ui-task'
import { useT } from '../hooks/use-translation'
import { settingsStore } from '../state/app'
import { useComposerFocusRegistration } from '../state/composer-focus'
import { useTextInputFocusTracking } from '../state/focus'
import { useStoreSelector } from '../state/use-store'
import { useWindowPresentation } from '../state/window-presentation'
import { useTheme } from '../theme/context'
import { PluginChatRow } from './PluginChatRow'
import { ActionButton, FormError } from './ui/Forms/Form'
import { Text } from './ui/Texts/Text'

const statusLabels: Record<PluginChannelSnapshot['status']['status'], MessageKey> = {
  connecting: 'plugins.status.connecting',
  connected: 'plugins.status.connected',
  disconnected: 'plugins.status.disconnected',
  error: 'plugins.status.error',
}

interface PluginChatPaneProps {
  channel: PluginWatchedChannel
  paneId: string
  headerLeading?: ReactNode
  onEditFeed?: () => void
  onChangeChannel: () => void
  onSplitRight: () => void
  onClosePanel: () => void
  onMoveToHome: () => Promise<void>
}

const PluginChatMessages = memo(function PluginChatMessages({
  messages,
}: {
  messages: readonly PluginChannelMessage[] | undefined
}) {
  const theme = useTheme()
  const { zoom } = useWindowPresentation()
  const fontSize =
    useStoreSelector(settingsStore, (settings) => settings?.fontSize ?? DEFAULT_SETTINGS.fontSize) *
    zoom
  const chatTheme = useStoreSelector(
    settingsStore,
    (settings) => settings?.chatTheme ?? DEFAULT_SETTINGS.chatTheme,
  )
  const showTimestamp = useStoreSelector(settingsStore, (settings) => settings?.showTimestamp)
  const showMessageBorders = useStoreSelector(
    settingsStore,
    (settings) => settings?.showMessageBorders,
  )
  const estimatedItemHeight = Math.round(fontSize * (chatTheme === 'compact' ? 2.1 : 4))
  return (
    <virtual-list
      testId="plugin-chat-messages"
      alignment="bottom"
      followTail
      estimatedItemHeight={estimatedItemHeight}
      style={{ flexGrow: 1, minHeight: 0, scrollbarColor: theme.scrollbar, scrollbarWidth: 5 }}
    >
      {messages?.map((message) => (
        <PluginChatRow
          key={message.id}
          message={message}
          fontSize={fontSize}
          chatTheme={chatTheme}
          showTimestamp={showTimestamp}
          showMessageBorders={showMessageBorders}
        />
      ))}
    </virtual-list>
  )
})

export function PluginChatPane({
  channel,
  paneId,
  headerLeading,
  onEditFeed,
  onChangeChannel,
  onSplitRight,
  onClosePanel,
  onMoveToHome,
}: PluginChatPaneProps) {
  const backend = useBackend()
  const theme = useTheme()
  const { t } = useT()
  const renderer = useGpuixRequired()
  const input = useRef<PublicInstance | null>(null)
  const sendingRef = useRef(false)
  const movingRef = useRef(false)
  const [snapshot, setSnapshot] = useState<PluginChannelSnapshot>()
  const [text, setText] = useState('')
  const [sending, setSending] = useState(false)
  const [sendError, setSendError] = useState('')
  const [moving, setMoving] = useState(false)
  const [focused, setFocused] = useState(false)
  const focus = useTextInputFocusTracking(setFocused)
  const lifetime = useRef(false)
  useComposerFocusRegistration(`${paneId}:${channel.id}`, renderer, input, channel.id)
  useEffect(() => {
    lifetime.current = true
    const off = backend.api.observePluginChannel(channel.id, setSnapshot)
    return () => {
      lifetime.current = false
      off()
    }
  }, [backend, channel.id])

  const status = snapshot?.status
  const writable = status?.status === 'connected' && snapshot?.canSend
  const statusText = status?.error
    ? sanitizeDisplayText(status.error)
    : t(statusLabels[status?.status ?? 'connecting'])
  const readOnly = status?.status === 'connected' && !snapshot?.canSend
  const command = parsePluginCommand(text.trim())
  const pluginCommand = command && backend.plugins?.hasCommand(command.name) ? command : null
  const canSend = Boolean(text.trim()) && (Boolean(writable) || pluginCommand !== null)

  async function submit() {
    if (sendingRef.current || !canSend) return
    sendingRef.current = true
    setSending(true)
    setSendError('')
    try {
      const output = text.trim()
      if (pluginCommand && backend.plugins) {
        await backend.plugins.runCommand(pluginCommand.name, {
          text: output,
          args: pluginCommand.args,
          channel: {
            platform: channel.platform,
            id: channel.channelSlug,
            name: channel.displayName,
            watchedChannelId: channel.id,
          },
        })
      } else {
        await backend.api.sendPluginChannelMessage({ id: channel.id, text: output })
      }
      if (lifetime.current) setText((current) => (current === text ? '' : current))
    } catch (cause) {
      if (lifetime.current) setSendError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      sendingRef.current = false
      if (lifetime.current) setSending(false)
    }
  }

  async function moveToHome() {
    if (movingRef.current) return
    movingRef.current = true
    setMoving(true)
    try {
      await onMoveToHome()
    } finally {
      movingRef.current = false
      if (lifetime.current) setMoving(false)
    }
  }

  return (
    <div
      testId="plugin-chat"
      style={{ display: 'flex', flexDirection: 'column', flexGrow: 1, minHeight: 0 }}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          flexWrap: 'wrap',
          gap: 6,
          alignItems: 'center',
          padding: 6,
          borderBottomWidth: 1,
          borderColor: theme.border,
        }}
      >
        {headerLeading}
        <div style={{ display: 'flex', flexDirection: 'column', flexGrow: 1, minWidth: 0 }}>
          <Text style={{ color: theme.text, fontSize: 13, fontWeight: 600 }}>
            {channel.displayName}
          </Text>
          <Text
            testId="plugin-chat-status"
            style={{ color: status?.error ? theme.dangerText : theme.text2, fontSize: 11 }}
          >
            {`${channel.transportName} · ${statusText}${readOnly ? ` · ${t('plugins.readOnly')}` : ''}`}
          </Text>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: 4 }}>
          {onEditFeed ? (
            <ActionButton testId="plugin-chat-combine" onClick={onEditFeed}>
              {t('chat.feed.combine')}
            </ActionButton>
          ) : null}
          <ActionButton
            testId="plugin-chat-move-home"
            disabled={moving}
            onClick={() => runUiTask(moveToHome())}
          >
            {t('plugins.action.moveToHome')}
          </ActionButton>
          <ActionButton onClick={onChangeChannel}>{t('plugins.action.channel')}</ActionButton>
          <ActionButton onClick={onSplitRight}>{t('plugins.action.split')}</ActionButton>
          <ActionButton onClick={onClosePanel}>{t('common.close')}</ActionButton>
        </div>
      </div>
      <PluginChatMessages messages={snapshot?.messages} />
      <div style={{ padding: 6, display: 'flex', flexDirection: 'column', gap: 4 }}>
        <FormError>{sanitizeDisplayText(sendError)}</FormError>
        <div style={{ display: 'flex', flexDirection: 'row', gap: 4 }}>
          <input
            ref={input}
            testId="plugin-chat-input"
            aria-label={t('plugins.input.label')}
            value={text}
            placeholder={
              writable ? t('plugins.input.placeholderSend') : t('plugins.input.placeholderCommand')
            }
            {...focus}
            onChange={(event) => setText(event.value ?? '')}
            onSubmit={() => void submit()}
            theme={{ caret: theme.link }}
            style={{
              flexGrow: 1,
              minWidth: 0,
              color: theme.text,
              fontSize: 13,
              padding: 6,
              borderRadius: 5,
              borderWidth: 1,
              borderColor: focused ? theme.link : theme.border,
              backgroundColor: theme.surface2,
            }}
          />
          <ActionButton
            testId="plugin-chat-send"
            primary
            disabled={!canSend || sending}
            onClick={() => void submit()}
          >
            {sending
              ? t('plugins.action.sending')
              : pluginCommand
                ? t('plugins.action.run')
                : t('plugins.action.send')}
          </ActionButton>
        </div>
      </div>
    </div>
  )
}
