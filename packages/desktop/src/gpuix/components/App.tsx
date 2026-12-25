import { motion, useGpuixRequired } from '@gpuix/react'
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react'
/**
 * The app header, tabbed content, modals and toasts sit below the native titlebar.
 */

import { APP_VERSION } from '../../build-info'
import { shouldPreviewChangelog } from '../../changelog-config'
import {
  isPluginPlatform,
  isPluginWatchedChannel,
  type WatchedPlatform,
} from '../../watched-channels/plugin-channel-types'
import { useBackend, useBackendEvent } from '../backend-context'
import { registerBundledFonts } from '../fonts'
import { runUiTask } from '../hooks/run-ui-task'
import { useT } from '../hooks/use-translation'
import { parseHotkeyChoice } from '../hotkey-bindings'
import { accountsStore } from '../state/accounts'
import { useHotkeyContext, useHotkeyRoute } from '../state/action-bindings'
import { getActivePane } from '../state/active-pane'
import {
  activeTabStore,
  activeWatchedTabStore,
  noticeStore,
  settingsStore,
  streamStatusStore,
  tabChannelIdsStore,
  tabChannelNamesStore,
  watchedChannelsStore,
  showNotice,
} from '../state/app'
import {
  chatTabsStore,
  openChannelChatTab,
  tabsForChannels,
  createEmptyChatTab,
  createChatFeedTab,
  reorderChatTab,
} from '../state/chat-tabs'
import { useDesktopWindows } from '../state/desktop-windows'
import { registerHotkeyActions } from '../state/hotkeys'
import { closeChatTab } from '../state/layout'
import { loadLayout, splitPanel, reopenClosedSplit } from '../state/layout'
import { allPanels, layoutStore } from '../state/layout-state'
import { messageSimilarityPreferences } from '../state/message-similarity'
import { setMainTab } from '../state/settings-session'
import { saveStreamerMode } from '../state/streamer-mode'
import { visitChatTab, navigateChatTabHistory } from '../state/tab-history'
import { clearTabUnread } from '../state/tab-unread'
import { useStore } from '../state/use-store'
import { changeWindowPresentation, useWindowPresentation } from '../state/window-presentation'
import { useWindowScope } from '../state/window-scope'
import { withAlpha } from '../theme'
import {
  AppFontSizeContext,
  ChatFontContext,
  FontContext,
  resolveAppFontSize,
  resolveChatFont,
  resolveFont,
  resolveTheme,
  ThemeContext,
  useTheme,
} from '../theme/context'
import { loadPendingChangelog, type PendingChangelog } from '../update-changelog'
import {
  dismissUpdateToast,
  initialUpdateToastState,
  nextUpdateToastState,
} from '../update-toast-state'
import { AppNavigation } from './AppNavigation'
import { ChannelTabBar, type WatchedLiveStatus } from './ChannelTabBar'
import { TabSelectorModal, type TabItem } from './TabSelectorModal'
import { NewYearGarland } from './theme-attribute/new-year/NewYearGarland'
import { NewYearSnow } from './theme-attribute/new-year/NewYearSnow'
import { TwitchDeviceDialog } from './TwitchDeviceDialog'
import { ActionButton } from './ui/Forms/Form'
import { Icon } from './ui/Icons/Icon'
import { Modal } from './ui/Modals/Modal'
import { Text } from './ui/Texts/Text'
import { WatchedView } from './WatchedView'

const AddChannelModal = lazy(() =>
  import('./AddChannelModal').then((module) => ({ default: module.AddChannelModal })),
)
const ObsRemoteController = lazy(() =>
  import('./obs-remote/ObsRemoteController').then((module) => ({
    default: module.ObsRemoteController,
  })),
)
const PlatformsPanel = lazy(() =>
  import('./platforms-panel').then((module) => ({ default: module.PlatformsPanel })),
)
const SavedAccounts = lazy(() =>
  import('./saved-accounts').then((module) => ({ default: module.SavedAccounts })),
)
const SearchAllChatsDialog = lazy(() =>
  import('./SearchAllChatsDialog').then((module) => ({ default: module.SearchAllChatsDialog })),
)
const SettingsPanel = lazy(() =>
  import('./settings-panel').then((module) => ({ default: module.SettingsPanel })),
)
const TwitchActivitiesPanel = lazy(() =>
  import('./TwitchActivitiesPanel').then((module) => ({ default: module.TwitchActivitiesPanel })),
)
const UpdateChangelogModal = lazy(() =>
  import('./update-changelog').then((module) => ({ default: module.UpdateChangelogModal })),
)
import {
  useWindowsCustomChrome,
  WINDOWS_HEADER_CONTROL_HEIGHT,
  WindowDragRegion,
  WindowsWindowControls,
} from './WindowTitleBar'

/** Transient top-center toast (port of ChatNotice.vue). */
export function ChatNotice() {
  const notice = useStore(noticeStore)
  const theme = useTheme()
  if (!notice) return null

  const palette =
    notice.kind === 'success'
      ? { bg: 'rgba(20, 83, 45, 0.97)', text: '#bbf7d0', dot: '#22c55e' }
      : notice.kind === 'error'
        ? { bg: 'rgba(127, 29, 29, 0.97)', text: '#fecaca', dot: '#ef4444' }
        : { bg: theme.popover, text: theme.text, dot: theme.accent.primary }

  return (
    <div
      style={{
        position: 'absolute',
        top: 12,
        left: 12,
        right: 12,
        pointerEvents: 'none',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
      }}
    >
      <motion.div
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        transition={{ duration: 0.18, ease: 'easeOut' }}
        style={{
          display: 'flex',
          flexDirection: 'row',
          maxWidth: '100%',
          alignItems: 'center',
          gap: 8,
          backgroundColor: palette.bg,
          borderRadius: 10,
          paddingTop: 8,
          paddingBottom: 8,
          paddingLeft: 12,
          paddingRight: 12,
          boxShadow: {
            offsetX: 0,
            offsetY: 4,
            blurRadius: 16,
            spreadRadius: 0,
            color: '#00000055',
          },
        }}
      >
        <div
          style={{
            width: 8,
            height: 8,
            flexShrink: 0,
            borderRadius: 4,
            backgroundColor: palette.dot,
          }}
        />
        <Text
          testId="chat-notice-text"
          style={{
            fontSize: 13,
            color: palette.text,
            minWidth: 0,
            flexShrink: 1,
            whiteSpace: 'normal',
          }}
        >
          {notice.text}
        </Text>
      </motion.div>
    </div>
  )
}

const UPDATE_TOAST_WIDTH = 320
const UPDATE_TOAST_PADDING = 12
// Border-box width minus padding and the 1px border on each side.
const UPDATE_TOAST_CONTENT_WIDTH = UPDATE_TOAST_WIDTH - UPDATE_TOAST_PADDING * 2 - 2
const BUSY_BAR_WIDTH = 72
// The toast grows upward when its buttons appear, so a click aimed at the old close
// icon can land on the new primary button. Clicks this soon after are ignored.
const FRESH_ACTIONS_GUARD_MS = 600

/** Indeterminate progress: a segment sliding back and forth along the track. */
function UpdateBusyBar() {
  const theme = useTheme()
  const [forward, setForward] = useState(true)
  return (
    <div
      style={{
        position: 'relative',
        height: 4,
        borderRadius: 2,
        backgroundColor: theme.fill,
        overflow: 'hidden',
      }}
    >
      <motion.div
        initial={{ left: 0 }}
        animate={{ left: forward ? UPDATE_TOAST_CONTENT_WIDTH - BUSY_BAR_WIDTH : 0 }}
        transition={{ duration: 0.8, ease: 'easeInOut' }}
        onMotionComplete={() => setForward((value) => !value)}
        style={{
          position: 'absolute',
          top: 0,
          width: BUSY_BAR_WIDTH,
          height: 4,
          borderRadius: 2,
          backgroundColor: theme.accent.primary,
        }}
      />
    </div>
  )
}

/** Wraps actions so they ignore clicks made right after `actionsKey` changed. */
function useFreshActionsGuard(actionsKey: string | null) {
  const shownAt = useRef(0)
  useEffect(
    () => {
      shownAt.current = performance.now()
    },
    // The key is the trigger: new actions restart the guard window.
    // oxlint-disable-next-line react/exhaustive-effect-dependencies
    [actionsKey],
  )
  return (action: () => void) => () => {
    if (performance.now() - shownAt.current >= FRESH_ACTIONS_GUARD_MS) action()
  }
}

/**
 * Update notification toast (port of App.vue's update-toast). Driven by the
 * backend's `update_status` events: 'checking' / 'update-available' /
 * 'downloading' (progress) / 'download-complete' / 'applying' /
 * 'no-update' / 'update-error' / 'idle' (dismiss).
 */
export function UpdateToast() {
  const backend = useBackend()
  const theme = useTheme()
  const { t } = useT()
  const [toast, setToast] = useState(initialUpdateToastState)
  const { update, dismissed } = toast
  const dismiss = () => setToast(dismissUpdateToast)
  const guarded = useFreshActionsGuard(
    update && !dismissed ? `${update.status}:${update.hash ?? ''}` : null,
  )

  useBackendEvent('update_status', (status) => {
    setToast((current) => nextUpdateToastState(current, status))
  })

  // 'no-update' and errors are informational — auto-hide them.
  useEffect(() => {
    if (!update || dismissed) return
    if (update.status !== 'no-update' && update.status !== 'update-error') return
    const timer = setTimeout(() => setToast(dismissUpdateToast), 5000)
    return () => clearTimeout(timer)
  }, [update, dismissed])

  if (!update || dismissed) return null

  return (
    <div
      style={{
        position: 'absolute',
        right: 12,
        bottom: 12,
        pointerEvents: 'auto',
        display: 'flex',
        flexDirection: 'column',
        gap: 12,
        width: UPDATE_TOAST_WIDTH,
        backgroundColor: theme.popover,
        borderWidth: 1,
        borderColor: theme.dialogBorder,
        borderRadius: 10,
        padding: UPDATE_TOAST_PADDING,
        boxShadow: {
          offsetX: 0,
          offsetY: 4,
          blurRadius: 16,
          spreadRadius: 0,
          color: '#00000055',
        },
      }}
    >
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'flex-start', gap: 8 }}>
        <Text style={{ flexGrow: 1, flexShrink: 1, minWidth: 0, fontSize: 13, color: theme.text }}>
          {update.status === 'downloading' && typeof update.progress === 'number'
            ? `${update.message} — ${Math.round(update.progress)}%`
            : update.message}
        </Text>
        <div
          onClick={dismiss}
          style={{
            display: 'flex',
            flexShrink: 0,
            cursor: 'pointer',
            borderRadius: 4,
            padding: 2,
            hover: { backgroundColor: theme.fillHover },
          }}
        >
          <Icon name="close" size={14} color={theme.text2} />
        </div>
      </div>
      {update.status === 'downloading' ? (
        <div
          style={{ height: 4, borderRadius: 2, backgroundColor: theme.fill, overflow: 'hidden' }}
        >
          <div
            style={{
              width: `${Math.round(update.progress ?? 0)}%`,
              height: '100%',
              borderRadius: 2,
              backgroundColor: theme.accent.primary,
            }}
          />
        </div>
      ) : null}
      {update.status === 'checking' || update.status === 'applying' ? <UpdateBusyBar /> : null}
      {update.status === 'update-available' ? (
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'flex-end', gap: 8 }}>
          <ActionButton
            onClick={guarded(() => {
              const { hash } = update
              if (hash) runUiTask(backend.api.skipUpdate({ hash }))
              dismiss()
            })}
          >
            {t('app.update.skip')}
          </ActionButton>
          <ActionButton primary onClick={guarded(() => runUiTask(backend.api.downloadUpdate()))}>
            {t('app.update.download')}
          </ActionButton>
        </div>
      ) : null}
      {update.status === 'download-complete' ? (
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'flex-end', gap: 8 }}>
          <ActionButton onClick={guarded(dismiss)}>{t('app.update.notNow')}</ActionButton>
          <ActionButton primary onClick={guarded(() => runUiTask(backend.api.applyUpdate()))}>
            {t('app.update.restartToApply')}
          </ActionButton>
        </div>
      ) : null}
    </div>
  )
}

export function App() {
  const backend = useBackend()
  const { t, language } = useT()
  const windows = useDesktopWindows()
  const scope = useWindowScope()
  const presentation = useWindowPresentation()
  const windowsChrome = useWindowsCustomChrome()
  // Runs during the first render — before the first layout — so text that
  // names Inter/Manrope never falls back. Idempotent across hot remounts.
  registerBundledFonts(useGpuixRequired())
  const settings = useStore(settingsStore)
  const activeTab = useStore(activeTabStore)
  const accounts = useStore(accountsStore)
  const watchedChannels = useStore(watchedChannelsStore)
  const tabChannelIds = useStore(tabChannelIdsStore)
  const chatTabs = useStore(chatTabsStore)
  const activeWatchedTab = useStore(activeWatchedTabStore)
  const tabChannelNames = useStore(tabChannelNamesStore)
  const layouts = useStore(layoutStore)
  const streamStatuses = useStore(streamStatusStore)

  const [showAddModal, setShowAddModal] = useState(false)
  const [showTabSelector, setShowTabSelector] = useState(false)
  const [showAllChatSearch, setShowAllChatSearch] = useState(false)
  const [showAccounts, setShowAccounts] = useState(false)
  const [showFollowing, setShowFollowing] = useState(false)
  const [showChangelog, setShowChangelog] = useState(false)
  const [changelogData, setChangelogData] = useState<PendingChangelog | null>(null)
  const [hasOpenedObsRemote, setHasOpenedObsRemote] = useState(false)
  const obsRemoteActive = activeTab === 'obs-remote'
  if (obsRemoteActive && !hasOpenedObsRemote) setHasOpenedObsRemote(true)

  const theme = resolveTheme(settings)
  const font = resolveFont(settings)
  const appFontSize = resolveAppFontSize(settings)
  const chatFont = resolveChatFont(settings)

  useEffect(() => {
    let mounted = true
    runUiTask(
      loadPendingChangelog(APP_VERSION, backend.api, {
        preview: shouldPreviewChangelog(),
      }).then((changelog) => {
        if (!mounted || !changelog) return
        setChangelogData(changelog)
        setShowChangelog(true)
      }),
    )
    return () => {
      mounted = false
    }
  }, [backend])

  // Global hotkeys (Ctrl+K etc.) are dispatched from main.tsx's render().
  useEffect(() => {
    return registerHotkeyActions(
      {
        openAddChannel: () => setShowAddModal(true),
        openTabSelector: () => setShowTabSelector(true),
        openAllChatSearch: () => setShowAllChatSearch(true),
        isChatActive: () => activeTabStore.get() === 'chat',
      },
      scope,
    )
  }, [scope])
  useEffect(() => visitChatTab(activeWatchedTab, scope), [activeWatchedTab, scope])

  const tabWatchedChannels = useMemo(
    () => tabsForChannels(watchedChannels, tabChannelIds, chatTabs.value.metadata, layouts),
    [watchedChannels, tabChannelIds, chatTabs.value.metadata, layouts],
  )

  const watchedLiveStatuses = useMemo(() => {
    const channels = new Map<string, WatchedLiveStatus>()
    for (const ch of watchedChannels) {
      if (isPluginWatchedChannel(ch) || ch.platform === 'youtube') continue
      const status = streamStatuses.get(`${ch.platform}:${ch.channelSlug.toLowerCase()}`)
      channels.set(ch.id, { isLive: status?.isLive ?? false })
    }
    const tabs = new Map(channels)
    for (const tab of tabWatchedChannels) {
      const status = tab.sourceChannelIds
        ? { isLive: tab.sourceChannelIds.some((id) => channels.get(id)?.isLive) }
        : channels.get(tab.sourceChannelId)
      if (status) tabs.set(tab.id, status)
    }
    return tabs
  }, [watchedChannels, streamStatuses, tabWatchedChannels])

  const tabSelectorItems = useMemo<TabItem[]>(() => {
    const items: TabItem[] = [{ id: 'home', label: t('app.tabs.home') }]
    for (const ch of tabWatchedChannels) {
      items.push({
        id: ch.id,
        label:
          chatTabs.value.metadata[ch.id]?.title ??
          tabChannelNames.get(ch.id)?.join(', ') ??
          ch.displayName,
        platform: ch.platform,
        isLive: watchedLiveStatuses.get(ch.id)?.isLive ?? false,
      })
    }
    return items
    // The home tab label is translated: rebuild the list when the UI language changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    tabWatchedChannels,
    tabChannelNames,
    watchedLiveStatuses,
    chatTabs.value.metadata,
    t,
    language,
  ])

  const selectWatchedTab = (id: string) => {
    clearTabUnread(id)
    activeWatchedTabStore.set(id)
    setMainTab('chat')
  }

  const onAddChannel = async (platform: WatchedPlatform, channelSlug: string) => {
    try {
      const channel = await backend.api.addWatchedChannel({ platform, channelSlug })
      watchedChannelsStore.set(await backend.api.getWatchedChannels())
      // Adding a chat that is already open opens it once more, e.g. to send from another account.
      await openChannelChatTab(backend, channel, { another: true })
      setShowAddModal(false)
      showNotice('success', t('app.notice.watching', { name: channel.displayName }))
    } catch (error) {
      console.error('[App] addWatchedChannel failed:', error)
      showNotice('error', t('app.notice.addChannelFailed', { error: String(error) }))
    }
  }

  const onRemoveChannel = async (id: string) => {
    try {
      await closeChatTab(backend, id)
    } catch (error) {
      showNotice('error', t('app.notice.closeTabFailed', { error: String(error) }))
    }
  }

  const pluginChannelIds = useMemo(
    () => new Set(watchedChannels.filter(isPluginWatchedChannel).map((ch) => ch.id)),
    [watchedChannels],
  )
  const visibleTabs =
    presentation.tabVisibility === 'liveOnly'
      ? tabWatchedChannels.filter(
          (tab) =>
            tab.id === activeWatchedTab ||
            (tab.platform !== undefined && isPluginPlatform(tab.platform)) ||
            tab.sourceChannelIds?.some((id) => pluginChannelIds.has(id)) ||
            watchedLiveStatuses.get(tab.id)?.isLive,
        )
      : tabWatchedChannels
  const visibleTabIds = ['home', ...visibleTabs.map((tab) => tab.id)]
  const activePanel = () => {
    const panels = allPanels(layoutStore.get().get(activeWatchedTab)?.layout ?? null)
    const active = getActivePane(scope)
    return panels.find((panel) => `${activeWatchedTab}:${panel.id}` === active?.paneId) ?? panels[0]
  }
  useHotkeyContext({
    id: 'window',
    category: 'window',
    handlers: {
      newSplit: async () => {
        if (!layoutStore.get().get(activeWatchedTab)?.layout)
          await loadLayout(backend, activeWatchedTab)
        const panel = activePanel()
        if (!panel) throw new Error(t('app.error.layoutUnavailable'))
        setMainTab('chat')
        await splitPanel(backend, activeWatchedTab, panel.id, 'vertical', scope)
      },
      newTab: () => createEmptyChatTab(backend),
      openSettings: () => activeTabStore.set('settings'),
      openAccountSelector: () => setShowAccounts(true),
      openQuickSwitcher: () => setShowTabSelector(true),
      quit: windows ? () => windows.quit() : null,
      removeTab: activeWatchedTab !== 'home' ? () => closeChatTab(backend, activeWatchedTab) : null,
      reopenSplit: () => reopenClosedSplit(backend),
      toggleLocalR9K: async () => {
        await messageSimilarityPreferences.load(backend.api)
        const value = messageSimilarityPreferences.store.get().value
        await messageSimilarityPreferences.save(backend.api, {
          ...value,
          hideSimilar: !value.hideSimilar,
        })
      },
      setStreamerMode: ([mode]) =>
        saveStreamerMode(
          backend,
          parseHotkeyChoice(mode ?? 'toggle', ['on', 'off', 'auto', 'toggle']),
        ),
      selectTabHistoryBack: () => {
        const id = navigateChatTabHistory(-1, activeWatchedTab, ['home', ...tabChannelIds], scope)
        if (id) selectWatchedTab(id)
      },
      selectTabHistoryForward: () => {
        const id = navigateChatTabHistory(1, activeWatchedTab, ['home', ...tabChannelIds], scope)
        if (id) selectWatchedTab(id)
      },
      openFollowedChannels: accounts.some((account) => account.platform === 'twitch')
        ? () => setShowFollowing(true)
        : null,
      moveTab:
        activeWatchedTab !== 'home'
          ? ([argument]) => {
              const index = tabChannelIds.indexOf(activeWatchedTab)
              const target =
                argument === 'next'
                  ? index + 1
                  : argument === 'previous'
                    ? index - 1
                    : Number(argument)
              return reorderChatTab(
                backend,
                activeWatchedTab,
                Math.max(0, Math.min(tabChannelIds.length - 1, target)),
              )
            }
          : null,
      openTab: ([argument]) => {
        const index = visibleTabIds.indexOf(activeWatchedTab)
        const target =
          argument === 'last'
            ? visibleTabIds.length - 1
            : argument === 'next'
              ? (index + 1) % visibleTabIds.length
              : argument === 'previous'
                ? (index - 1 + visibleTabIds.length) % visibleTabIds.length
                : Number(argument)
        const id = visibleTabIds[target]
        if (id) selectWatchedTab(id)
      },
      popup: windows
        ? ([kind]) =>
            windows.openChat(activeWatchedTab, kind === 'split' ? activePanel()?.id : undefined)
        : null,
      zoom: ([argument]) => changeWindowPresentation(backend.api, scope, 'zoom', argument),
      setTabVisibility: ([argument]) =>
        changeWindowPresentation(backend.api, scope, 'tabs', argument),
    },
  })
  useHotkeyRoute(['window'])

  return (
    <ThemeContext.Provider value={theme}>
      <FontContext.Provider value={font}>
        <AppFontSizeContext.Provider value={appFontSize}>
          <ChatFontContext.Provider value={chatFont}>
            <div
              style={{
                position: 'relative',
                display: 'flex',
                flexDirection: 'column',
                width: '100%',
                height: '100%',
                backgroundColor: theme.windowBackground ?? theme.bg,
                // Inherited by every text subtree (GPUI's default wash is blue).
                selectionColor: withAlpha(theme.accent.primary, 0.35),
              }}
            >
              <WindowDragRegion
                testId="app-header"
                style={{
                  flexShrink: 0,
                  backgroundColor: theme.navBg,
                  borderBottomWidth: 1,
                  borderColor: theme.border,
                }}
              >
                <div
                  style={{
                    display: 'flex',
                    flexDirection: 'row',
                    alignItems: 'flex-start',
                    width: '100%',
                    minWidth: 0,
                  }}
                >
                  <div style={{ flexGrow: 1, minWidth: 0 }}>
                    <ChannelTabBar
                      flushRight={windowsChrome}
                      leading={<AppNavigation onSearchAll={() => setShowAllChatSearch(true)} />}
                      tabs={
                        activeTab === 'chat' && presentation.tabVisibility !== 'off'
                          ? {
                              watchedChannels: visibleTabs,
                              compact: settings?.tabStyle === 'compact',
                              extendWrappedTabs: settings?.extendWrappedTabs === true,
                              activeTabId: activeWatchedTab,
                              watchedLiveStatuses,
                              tabChannelNames,
                              onSelectTab: selectWatchedTab,
                              onAddChannel: () => setShowAddModal(true),
                              onRemoveChannel: (id) => void onRemoveChannel(id),
                            }
                          : undefined
                      }
                      trailing={
                        windowsChrome ? (
                          <div
                            testId="window-titlebar-drag"
                            style={{
                              flexGrow: 1,
                              minWidth: 0,
                              height: 30,
                              alignSelf: 'stretch',
                            }}
                          />
                        ) : null
                      }
                    />
                  </div>
                  {windowsChrome ? (
                    <div
                      style={{
                        display: 'flex',
                        flexDirection: 'row',
                        flexShrink: 0,
                        alignSelf: 'flex-start',
                        alignItems: 'stretch',
                        height: WINDOWS_HEADER_CONTROL_HEIGHT,
                      }}
                    >
                      <div
                        testId="window-titlebar-drag-spacer"
                        style={{ width: 24, height: WINDOWS_HEADER_CONTROL_HEIGHT }}
                      />
                      <WindowsWindowControls height={WINDOWS_HEADER_CONTROL_HEIGHT} />
                    </div>
                  ) : null}
                </div>
                <NewYearGarland />
              </WindowDragRegion>

              <div
                style={{
                  flexGrow: 1,
                  minHeight: 0,
                  display: 'flex',
                  flexDirection: 'column',
                  position: 'relative',
                }}
              >
                {activeTab === 'chat' ? (
                  <WatchedView
                    tabId={activeWatchedTab}
                    onGoToPlatforms={() => setMainTab('platforms')}
                  />
                ) : null}
                <Suspense fallback={null}>
                  {activeTab === 'platforms' ? <PlatformsPanel /> : null}
                  {activeTab === 'settings' ? <SettingsPanel /> : null}
                  {hasOpenedObsRemote ? <ObsRemoteController active={obsRemoteActive} /> : null}
                </Suspense>
                {activeTab === 'chat' ? <NewYearSnow /> : null}
              </div>

              <Suspense fallback={null}>
                {showAddModal ? (
                  <AddChannelModal
                    onConfirm={(platform, slug) => void onAddChannel(platform, slug)}
                    onCreateFeed={(sources) => createChatFeedTab(backend, sources)}
                    onCancel={() => setShowAddModal(false)}
                  />
                ) : null}

                {showTabSelector ? (
                  <TabSelectorModal
                    tabs={tabSelectorItems}
                    activeTabId={activeWatchedTab}
                    onSelect={selectWatchedTab}
                    onClose={() => setShowTabSelector(false)}
                  />
                ) : null}
                {showAllChatSearch ? (
                  <SearchAllChatsDialog onClose={() => setShowAllChatSearch(false)} />
                ) : null}
                {showAccounts ? (
                  <Modal width={660} onClose={() => setShowAccounts(false)}>
                    <SavedAccounts />
                  </Modal>
                ) : null}
                <TwitchDeviceDialog />
                {showFollowing ? (
                  <TwitchActivitiesPanel
                    channelSlug={
                      accounts.find((account) => account.platform === 'twitch')?.username ?? ''
                    }
                    initialTab="following"
                    onClose={() => setShowFollowing(false)}
                  />
                ) : null}
                {showChangelog && changelogData ? (
                  <UpdateChangelogModal
                    version={changelogData.version}
                    releaseNotes={changelogData.releaseNotes}
                    publishedAt={changelogData.publishedAt}
                    onClose={() => {
                      setShowChangelog(false)
                      setChangelogData(null)
                    }}
                  />
                ) : null}
              </Suspense>

              <ChatNotice />
              <UpdateToast />
            </div>
          </ChatFontContext.Provider>
        </AppFontSizeContext.Provider>
      </FontContext.Provider>
    </ThemeContext.Provider>
  )
}
