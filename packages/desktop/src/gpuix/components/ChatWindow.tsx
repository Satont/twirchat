import { useGpuixRequired } from '@gpuix/react'
import { useCallback, useEffect, useRef, useState } from 'react'

import type { DesktopWindowDescriptor } from '../../services/window-session'
import { useBackend } from '../backend-context'
import { registerBundledFonts } from '../fonts'
import { runUiTask } from '../hooks/run-ui-task'
import { useT } from '../hooks/use-translation'
import { parseHotkeyChoice } from '../hotkey-bindings'
import { useHotkeyContext, useHotkeyRoute } from '../state/action-bindings'
import { getActivePane } from '../state/active-pane'
import { settingsStore, showNotice } from '../state/app'
import { registerChatWindowNavigator, setChatWindowReading } from '../state/chat-windows'
import { useDesktopWindows } from '../state/desktop-windows'
import { registerHotkeyActions } from '../state/hotkeys'
import { splitPanel, reopenClosedSplit } from '../state/layout'
import { allPanels, layoutStore } from '../state/layout-state'
import { messageSimilarityPreferences } from '../state/message-similarity'
import { requestLeaveSettings } from '../state/settings-session'
import { saveStreamerMode } from '../state/streamer-mode'
import { useStore } from '../state/use-store'
import { changeWindowPresentation } from '../state/window-presentation'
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
} from '../theme/context'
import { ChatNotice, UpdateToast } from './App'
import { PlatformsPanel } from './platforms-panel'
import { SearchAllChatsDialog } from './SearchAllChatsDialog'
import { SettingsPanel } from './settings-panel'
import { NewYearSnow } from './theme-attribute/new-year/NewYearSnow'
import { TwitchDeviceDialog } from './TwitchDeviceDialog'
import { ActionButton } from './ui/Forms/Form'
import { Modal } from './ui/Modals/Modal'
import { UserCardDialog } from './UserCardDialog'
import { WatchedView } from './WatchedView'
import { WindowTitleBar } from './WindowTitleBar'

export function ChatWindow({
  descriptor,
}: {
  descriptor: Exclude<DesktopWindowDescriptor, { kind: 'main' | 'image' }>
}) {
  const backend = useBackend()
  const { t } = useT()
  const scope = useWindowScope()
  const windows = useDesktopWindows()
  const closeUserCard = useCallback(() => {
    if (windows) runUiTask(windows.close())
  }, [windows])
  const settings = useStore(settingsStore)
  const theme = resolveTheme(settings)
  const [page, setPage] = useState<'chat' | 'settings' | 'accounts'>('chat')
  const [search, setSearch] = useState(false)
  const goToPage = (next: 'chat' | 'settings' | 'accounts') => {
    const navigate = () => {
      if (next === 'accounts' && windows?.descriptor.kind === 'user' && !windows.pinned) {
        windows.setPinned(true)
      }
      setPage(next)
    }
    if (page === 'settings' && next !== 'settings') requestLeaveSettings(navigate)
    else navigate()
  }
  const goToPageRef = useRef(goToPage)
  goToPageRef.current = goToPage
  useEffect(() => registerChatWindowNavigator(scope, () => goToPageRef.current('chat')), [scope])
  useEffect(() => {
    setChatWindowReading(scope, page === 'chat')
  }, [scope, page])
  registerBundledFonts(useGpuixRequired())
  const tabId = 'tabId' in descriptor ? descriptor.tabId : undefined
  useEffect(
    () =>
      registerHotkeyActions(
        {
          openAddChannel: () => {
            const panel = allPanels(
              tabId ? (layoutStore.get().get(tabId)?.layout ?? null) : null,
            )[0]
            if (tabId && panel)
              void splitPanel(backend, tabId, panel.id, 'vertical', scope).catch((error) =>
                showNotice('error', String(error)),
              )
          },
          openTabSelector: () => goToPageRef.current('chat'),
          openAllChatSearch: () => setSearch(true),
          isChatActive: () => page === 'chat',
        },
        scope,
      ),
    [backend, scope, tabId, page],
  )
  useHotkeyContext({
    id: 'window',
    category: 'window',
    handlers: {
      quit: windows ? () => windows.quit() : null,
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
      openSettings: () => setPage('settings'),
      openAccountSelector: () => goToPage('accounts'),
      reopenSplit: tabId ? () => reopenClosedSplit(backend, { scope, tabId }) : null,
      newSplit: tabId
        ? async () => {
            const layout = layoutStore.get().get(tabId)?.layout
            const active = getActivePane(scope)
            const panel =
              allPanels(layout ?? null).find(
                (panel) => `${tabId}:${panel.id}` === active?.paneId,
              ) ?? allPanels(layout ?? null)[0]
            if (panel) await splitPanel(backend, tabId, panel.id, 'vertical', scope)
          }
        : null,
      popup:
        tabId && windows
          ? ([kind]) =>
              windows.openChat(
                tabId,
                kind === 'split' ? getActivePane(scope)?.paneId.slice(tabId.length + 1) : undefined,
              )
          : null,
      zoom: ([argument]) => changeWindowPresentation(backend.api, scope, 'zoom', argument),
    },
  })
  useHotkeyRoute(['window'])
  return (
    <ThemeContext.Provider value={theme}>
      <FontContext.Provider value={resolveFont(settings)}>
        <AppFontSizeContext.Provider value={resolveAppFontSize(settings)}>
          <ChatFontContext.Provider value={resolveChatFont(settings)}>
            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                width: '100%',
                height: '100%',
                backgroundColor: theme.windowBackground ?? theme.bg,
                selectionColor: withAlpha(theme.accent.primary, 0.35),
                position: 'relative',
              }}
            >
              <WindowTitleBar title={descriptor.title} />
              {page !== 'chat' ? (
                <div style={{ padding: 8 }}>
                  <ActionButton onClick={() => goToPage('chat')}>
                    {t('app.window.backToChat')}
                  </ActionButton>
                </div>
              ) : null}
              <div
                style={{
                  flexGrow: 1,
                  minHeight: 0,
                  display: 'flex',
                  flexDirection: 'column',
                  position: 'relative',
                }}
              >
                {page === 'settings' ? (
                  <SettingsPanel />
                ) : descriptor.kind === 'user' ? (
                  <UserCardDialog target={descriptor.target} standalone onClose={closeUserCard} />
                ) : (
                  <WatchedView
                    tabId={descriptor.tabId}
                    onGoToPlatforms={() => goToPage('accounts')}
                  />
                )}
                {page === 'chat' && descriptor.kind !== 'user' ? <NewYearSnow /> : null}
              </div>
              {search ? <SearchAllChatsDialog onClose={() => setSearch(false)} /> : null}
              {page === 'accounts' ? (
                <Modal width={980} onClose={() => setPage('chat')}>
                  <PlatformsPanel />
                </Modal>
              ) : null}
              <TwitchDeviceDialog />
              <ChatNotice />
              <UpdateToast />
            </div>
          </ChatFontContext.Provider>
        </AppFontSizeContext.Provider>
      </FontContext.Provider>
    </ThemeContext.Provider>
  )
}
