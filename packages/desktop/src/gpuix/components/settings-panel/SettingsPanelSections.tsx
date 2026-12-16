import {
  HistorySection,
  ImageUploaderSection,
  NotificationsSection,
  PauseSection,
  RepliesSection,
  RulesSection,
  SelfPingSection,
  SimilaritySection,
  TimestampsSection,
  TwitchChatEventsSection,
  UsernamesSection,
} from './chat/ChatSections'
import { BotIntegrationSections } from './commands/BotIntegrationSections'
import { CommandsSection } from './commands/CommandsSection'
import { PlayersSection } from './commands/PlayersSection'
import { DonationsSection } from './donations/DonationsSection'
import { EmotesSection } from './emotes/EmotesSection'
import { AppearanceSection } from './general/AppearanceSection'
import { UpdatesSection } from './general/UpdatesSection'
import { IntegrationsSection } from './integrations/IntegrationsSection'
import { MigrationSection } from './migration/MigrationSection'
import { ModerationSection } from './moderation/ModerationSection'
import { OverlaySection } from './overlay/OverlaySection'
import { PluginsSection } from './plugins/PluginsSection'
import { StreamerModeSection } from './privacy/StreamerModeSection'
import { ShortcutsSection } from './shortcuts/ShortcutsSection'
import { TranslationSection } from './translation/TranslationSection'
import { TwirIntegrationSection } from './twir/TwirIntegrationSection'
import { TwitchSessionSection } from './twitch-session/TwitchSessionSection'
import type { SettingsSectionsProps } from './types'

export function SettingsPanelSections(props: SettingsSectionsProps) {
  return (
    <>
      <AppearanceSection
        local={props.local}
        patch={props.patch}
        appFooter={props.appFooter}
        sliderWidth={props.sliderWidth}
        paletteInputs={props.paletteInputs}
        invalidPalette={props.invalidPalette}
        selectTheme={props.selectTheme}
        selectThemeMode={props.selectThemeMode}
        editPalette={props.editPalette}
        resetPalette={props.resetPalette}
      />
      <MigrationSection />
      <CommandsSection />
      <TwirIntegrationSection local={props.local} patch={props.patch} appFooter={props.appFooter} />
      <BotIntegrationSections local={props.local} patch={props.patch} appFooter={props.appFooter} />
      <PlayersSection />
      <PluginsSection />
      <IntegrationsSection />
      <DonationsSection />
      <StreamerModeSection />
      <SimilaritySection />
      <TimestampsSection local={props.local} patch={props.patch} appFooter={props.appFooter} />
      <UsernamesSection local={props.local} patch={props.patch} appFooter={props.appFooter} />
      <RepliesSection local={props.local} patch={props.patch} appFooter={props.appFooter} />
      <TwitchChatEventsSection
        local={props.local}
        patch={props.patch}
        appFooter={props.appFooter}
      />
      <PauseSection />
      <TwitchSessionSection />
      <NotificationsSection />
      <RulesSection />
      <EmotesSection />
      <HistorySection />
      <ImageUploaderSection />
      <TranslationSection />
      <ModerationSection
        local={props.local}
        patch={props.patch}
        moderationResetKey={props.moderationResetKey}
        onModerationInvalidChange={props.onModerationInvalidChange}
      />
      <SelfPingSection local={props.local} patch={props.patch} appFooter={props.appFooter} />
      <UpdatesSection
        local={props.local}
        patch={props.patch}
        appFooter={props.appFooter}
        appVersion={props.appVersion}
        checkingUpdates={props.checkingUpdates}
        onCheckUpdates={props.onCheckUpdates}
      />
      <OverlaySection
        local={props.local}
        patch={props.patch}
        appFooter={props.appFooter}
        overlayUrl={props.overlayUrl}
        copyOverlayUrl={props.copyOverlayUrl}
        sliderWidth={props.sliderWidth}
      />
      <ShortcutsSection
        local={props.local}
        appFooter={props.appFooter}
        recordingAction={props.recordingAction}
        setRecordingAction={props.setRecordingAction}
      />
    </>
  )
}
