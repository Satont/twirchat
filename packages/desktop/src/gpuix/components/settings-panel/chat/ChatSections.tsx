import { useT } from '../../../hooks/use-translation'
import { useTheme } from '../../../theme/context'
import { formatChatAuthorName, PREVIEW_LOCALIZED_AUTHOR } from '../../../username-display'
import { SettingsRow, SettingsRowControl, SettingsSection } from '../../settings/SettingsLayout'
import { Switch } from '../../ui/Forms/Switch'
import { ToggleGroup } from '../../ui/Forms/ToggleGroup'
import { ColorPicker } from '../../ui/Pickers/ColorPicker'
import { ChatText } from '../../ui/Texts/Text'
import { RetainedSettingsEditor } from '../RetainedSettingsEditor'
import { ChatLoggingSettings } from './editors/ChatLoggingSettings'
import { ChatPauseSettings } from './editors/ChatPauseSettings'
import { ChatRulesSettings } from './editors/ChatRulesSettings'
import { ChatTimestampFormatSettings } from './editors/ChatTimestampFormatSettings'
import { ImageUploaderSettings } from './ImageUploaderSettings'
import { NotificationSettings } from './NotificationSettings'
import { SimilaritySettings } from './SimilaritySettings'
import type { ChatSimpleSectionProps } from './types'

export function TimestampsSection({ local, patch, appFooter }: ChatSimpleSectionProps) {
  const { t } = useT()
  return (
    <SettingsSection
      id="timestamps"
      icon="clock"
      title={t('settings.section.timestamps')}
      desc={t('settings.section.timestamps.desc')}
    >
      <ChatTimestampFormatSettings
        showTimestamp={local.showTimestamp}
        timestampFormat={local.timestampFormat}
        onShowTimestampChange={(showTimestamp) =>
          patch((draft) => {
            draft.showTimestamp = showTimestamp
          })
        }
        onTimestampFormatChange={(timestampFormat) =>
          patch((draft) => {
            draft.timestampFormat = timestampFormat
          })
        }
      />
      {appFooter('timestamps')}
    </SettingsSection>
  )
}

export function UsernamesSection({ local, patch, appFooter }: ChatSimpleSectionProps) {
  const { t } = useT()
  return (
    <SettingsSection
      id="usernames"
      icon="users"
      title={t('settings.section.usernames')}
      desc={t('settings.section.usernames.desc')}
    >
      <SettingsRow
        first
        last
        label={t('settings.chat.usernameDisplayMode')}
        hint={t('settings.chat.usernameDisplayModeHint', {
          example: formatChatAuthorName(PREVIEW_LOCALIZED_AUTHOR, local.usernameDisplayMode),
        })}
      >
        <SettingsRowControl>
          <ToggleGroup
            label={t('settings.chat.usernameDisplayMode')}
            value={local.usernameDisplayMode}
            options={[
              {
                value: 'localized-and-username',
                label: t('settings.chat.usernameDisplayMode.localizedAndUsername'),
                testId: 'username-display-localized-and-username',
              },
              {
                value: 'localized',
                label: t('settings.chat.usernameDisplayMode.localized'),
                testId: 'username-display-localized',
              },
              {
                value: 'username',
                label: t('settings.chat.usernameDisplayMode.username'),
                testId: 'username-display-username',
              },
            ]}
            onChange={(value) =>
              patch((draft) => {
                draft.usernameDisplayMode = value
              })
            }
          />
        </SettingsRowControl>
      </SettingsRow>
      {appFooter('usernames')}
    </SettingsSection>
  )
}

export function RepliesSection({ local, patch, appFooter }: ChatSimpleSectionProps) {
  const { t } = useT()
  return (
    <SettingsSection
      id="replies"
      icon="reply"
      title={t('settings.section.replies')}
      desc={t('settings.section.replies.desc')}
    >
      <SettingsRow
        first
        last
        label={t('settings.chat.replyOnDoubleClick')}
        hint={t('settings.chat.replyOnDoubleClickHint')}
      >
        <Switch
          testId="settings-reply-on-double-click"
          checked={local.replyOnDoubleClick}
          onChange={(value) =>
            patch((draft) => {
              draft.replyOnDoubleClick = value
            })
          }
        />
      </SettingsRow>
      {appFooter('replies')}
    </SettingsSection>
  )
}

export function TwitchChatEventsSection({ local, patch, appFooter }: ChatSimpleSectionProps) {
  const { t } = useT()
  return (
    <SettingsSection
      id="twitch-chat-events"
      icon="users"
      title={t('settings.section.twitch-chat-events')}
    >
      <SettingsRow first last label={t('settings.chat.showTwitchJoinPart')}>
        <Switch
          testId="settings-show-twitch-join-part"
          checked={local.showTwitchJoinPart}
          onChange={(value) =>
            patch((draft) => {
              draft.showTwitchJoinPart = value
            })
          }
        />
      </SettingsRow>
      {appFooter('twitch-chat-events')}
    </SettingsSection>
  )
}

export function PauseSection() {
  const { t } = useT()
  return (
    <SettingsSection
      id="pause"
      icon="pause"
      title={t('settings.section.pause')}
      desc={t('settings.section.pause.desc')}
    >
      <RetainedSettingsEditor component={ChatPauseSettings} />
    </SettingsSection>
  )
}

export function NotificationsSection() {
  const { t } = useT()
  return (
    <SettingsSection
      id="notifications"
      icon="bell"
      title={t('settings.section.notifications')}
      desc={t('settings.section.notifications.desc')}
    >
      <RetainedSettingsEditor component={NotificationSettings} />
    </SettingsSection>
  )
}

export function RulesSection() {
  const { t } = useT()
  return (
    <SettingsSection
      id="rules"
      icon="list"
      title={t('settings.section.rules')}
      desc={t('settings.section.rules.desc')}
    >
      <RetainedSettingsEditor component={ChatRulesSettings} />
    </SettingsSection>
  )
}

export function HistorySection() {
  const { t } = useT()
  return (
    <SettingsSection id="history" icon="calendar" title={t('settings.section.history')}>
      <RetainedSettingsEditor component={ChatLoggingSettings} />
    </SettingsSection>
  )
}

export function ImageUploaderSection() {
  const { t } = useT()
  return (
    <SettingsSection
      id="image-uploader"
      icon="externalLink"
      title={t('settings.section.image-uploader')}
    >
      <RetainedSettingsEditor component={ImageUploaderSettings} />
    </SettingsSection>
  )
}

export function SimilaritySection() {
  const { t } = useT()
  return (
    <SettingsSection
      id="similarity"
      icon="copy"
      title={t('settings.section.similarity')}
      desc={t('settings.section.similarity.desc')}
    >
      <RetainedSettingsEditor component={SimilaritySettings} />
    </SettingsSection>
  )
}

export function SelfPingSection({ local, patch, appFooter }: ChatSimpleSectionProps) {
  const theme = useTheme()
  const { t } = useT()
  return (
    <SettingsSection
      id="self-ping"
      icon="pin"
      title={t('settings.section.self-ping')}
      desc={t('settings.section.self-ping.desc')}
    >
      <SettingsRow
        first
        label={t('settings.selfPing.enable')}
        hint={t('settings.selfPing.enableHint')}
      >
        <Switch
          checked={local.selfPing.enabled}
          onChange={(value) =>
            patch((draft) => {
              draft.selfPing.enabled = value
            })
          }
        />
      </SettingsRow>
      <SettingsRow label={t('settings.selfPing.color')}>
        <ColorPicker
          testId="self-ping-color-picker"
          width={240}
          value={local.selfPing.color}
          onChange={(value) =>
            patch((draft) => {
              draft.selfPing.color = value
            })
          }
        />
      </SettingsRow>
      <SettingsRow
        last
        alignTop
        label={t('settings.selfPing.preview')}
        hint={t('settings.selfPing.previewHint')}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 4,
            paddingTop: 6,
            paddingBottom: 6,
            paddingLeft: 12,
            paddingRight: 12,
            borderRadius: 8,
            borderWidth: 1,
            borderColor: theme.border,
            minWidth: 0,
            maxWidth: '100%',
            flexWrap: 'wrap',
            backgroundColor: local.selfPing.enabled ? local.selfPing.color : undefined,
          }}
        >
          <ChatText
            style={{ fontSize: 13, fontWeight: 700, color: theme.accent.primary, flexShrink: 0 }}
          >
            {t('settings.selfPing.previewAuthor')}
          </ChatText>
          <ChatText style={{ fontSize: 13, color: theme.text }}>
            {t('settings.selfPing.previewMessage', { name: '@YourName' })}
          </ChatText>
        </div>
      </SettingsRow>
      {appFooter('self-ping')}
    </SettingsSection>
  )
}
