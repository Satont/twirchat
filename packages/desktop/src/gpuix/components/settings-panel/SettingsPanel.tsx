import { useGpuixRequired, useWindowSize, type PublicInstance } from '@gpuix/react'
import { DEFAULT_SETTINGS } from '@twirchat/shared/types'
import type { AppSettings, CustomPalette, HotkeySettings } from '@twirchat/shared/types'
import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react'

import { setLanguage } from '../../../i18n'
import { normalizePaletteField } from '../../../shared/theme-palette'
import { useBackend } from '../../backend-context'
import { focusPopupSearch } from '../../hooks/use-popup-hotkeys'
import { useT } from '../../hooks/use-translation'
import { nativeWindow } from '../../native-window'
import {
  resolveSettingsCategory,
  retainMountedSettingsSections,
  searchSettings,
  visibleSettingsSections,
  type SettingsCategoryId,
  type SettingsSectionId,
} from '../../settings-search'
import { useHotkeyContext, useHotkeyRoute } from '../../state/action-bindings'
import { settingsStore } from '../../state/app'
import { useOverlayClose } from '../../state/overlays'
import { bindSettingsSession, syncSettingsSession } from '../../state/settings-session'
import { useStore } from '../../state/use-store'
import { DEFAULT_CUSTOM_PALETTE } from '../../theme'
import { useTheme } from '../../theme/context'
import {
  SettingsDirtyReporterContext,
  SettingsFooter,
  SettingsSaveRegistryContext,
  SettingsSectionContext,
  type SettingsSectionController,
} from '../settings/SettingsLayout'
import { SettingsLeaveDialog } from '../settings/SettingsLeaveDialog'
import type { PaletteInputs } from './general/ThemeSettings'
import { customPaletteFor } from './general/utils'
import { buildOverlayUrl } from './overlay/utils'
import { SettingsCategoryNav } from './SettingsCategoryNav'
import { SettingsPanelHeader } from './SettingsPanelHeader'
import { SettingsPanelSections } from './SettingsPanelSections'
import { SettingsSearchEmptyState } from './SettingsSearchEmptyState'
import { HotkeyRecordingCapture } from './shortcuts/HotkeyRecordingCapture'
import type { AppSettingsSectionId, EditableSettings } from './types'
import { APP_SETTINGS_SECTIONS, appSectionDirty, makeLocal } from './utils'

export function SettingsPanel() {
  const theme = useTheme()
  const backend = useBackend()
  const { t } = useT()
  const settings = useStore(settingsStore)
  const renderer = useGpuixRequired()
  const windowSize = useWindowSize()
  const narrow = windowSize.width < 900
  const sliderWidth = narrow ? Math.max(80, Math.min(200, windowSize.width - 220)) : 200
  const [category, setCategory] = useState<SettingsCategoryId>('general')
  const [query, setQuery] = useState('')
  const searchRef = useRef<PublicInstance | null>(null)
  const contentRef = useRef<PublicInstance | null>(null)
  const navRefs = useRef(new Map<SettingsCategoryId, number>())
  const popupId = `popup:settings:${useId()}`

  useHotkeyContext({
    id: popupId,
    category: 'popupWindow',
    handlers: { search: () => focusPopupSearch(nativeWindow(renderer), searchRef) },
  })
  useHotkeyRoute([popupId, 'window'], true, 2)

  const search = useMemo(() => searchSettings(query), [query])
  const selectedCategory = resolveSettingsCategory(category, search)

  useEffect(() => {
    const timer = setTimeout(() => {
      if (contentRef.current) renderer.scrollTo?.(contentRef.current.id, 0, 0)
    }, 0)
    return () => clearTimeout(timer)
  }, [selectedCategory, query, renderer])

  const visibleIds = useMemo(
    () => visibleSettingsSections(selectedCategory, search),
    [selectedCategory, search],
  )
  const [visitedIds, setVisitedIds] = useState<ReadonlySet<SettingsSectionId>>(new Set())
  const mountedIds = useMemo(
    () => retainMountedSettingsSections(visitedIds, visibleIds),
    [visitedIds, visibleIds],
  )
  useEffect(() => {
    if (mountedIds !== visitedIds) setVisitedIds(mountedIds)
  }, [mountedIds, visitedIds])

  const selectCategory = (id: SettingsCategoryId) => {
    const element = navRefs.current.get(id)
    if (element !== undefined) renderer.focusElement?.(element)
    setCategory(id)
  }
  const clearQuery = () => {
    setQuery('')
    if (searchRef.current) renderer.focusElement?.(searchRef.current.id)
  }

  const [local, setLocal] = useState<EditableSettings>(() =>
    makeLocal(settings ?? DEFAULT_SETTINGS),
  )
  const [baselineLoaded, setBaselineLoaded] = useState(false)
  const [actionError, setActionError] = useState('')
  const [checkingUpdates, setCheckingUpdates] = useState(false)
  const [saveError, setSaveError] = useState('')
  const [globalSaving, setGlobalSaving] = useState(false)
  const [paletteInputs, setPaletteInputs] = useState<PaletteInputs>({})
  const invalidPalette = Object.values(paletteInputs).some((input) => input.invalid)
  const [invalidModerationButtons, setInvalidModerationButtons] = useState(false)
  const [moderationResetKey, setModerationResetKey] = useState(0)
  const [editorDirty, setEditorDirty] = useState<ReadonlySet<SettingsSectionId>>(new Set())
  const localRef = useRef(local)
  localRef.current = local
  const [persisted, setPersisted] = useState<EditableSettings>(() =>
    makeLocal(settings ?? DEFAULT_SETTINGS),
  )
  const persistedRef = useRef(persisted)
  persistedRef.current = persisted
  const globalSavingRef = useRef(false)
  const controllersRef = useRef(new Map<string, SettingsSectionController>())
  const saveRegistry = useMemo(
    () => ({
      register(key: string, controller: SettingsSectionController) {
        controllersRef.current.set(key, controller)
      },
      unregister(key: string) {
        controllersRef.current.delete(key)
      },
    }),
    [],
  )
  const baselineRevision = useRef(0)
  const ownPreview = useRef<AppSettings | null>(null)
  const [recordingAction, setRecordingAction] = useState<keyof HotkeySettings | null>(null)
  useOverlayClose(recordingAction !== null, () => setRecordingAction(null))
  const [appVersion, setAppVersion] = useState('…')

  const appDirty = useMemo(() => {
    const result = new Set<SettingsSectionId>()
    if (!baselineLoaded) return result
    for (const section of APP_SETTINGS_SECTIONS) {
      if (appSectionDirty(section, local, persisted)) result.add(section)
    }
    return result
  }, [baselineLoaded, local, persisted])

  const dirtySections = useMemo(() => {
    if (!editorDirty.size) return appDirty
    const result = new Set(appDirty)
    for (const id of editorDirty) result.add(id)
    return result
  }, [appDirty, editorDirty])

  const reportDirty = useCallback((id: SettingsSectionId, dirty: boolean) => {
    setEditorDirty((current) => {
      if (current.has(id) === dirty) return current
      const next = new Set(current)
      if (dirty) next.add(id)
      else next.delete(id)
      return next
    })
  }, [])

  const visibility = useMemo(
    () => ({
      visible: new Set(visibleIds),
      mounted: mountedIds,
      dirty: dirtySections,
      narrow,
      query,
    }),
    [visibleIds, mountedIds, dirtySections, narrow, query],
  )

  useEffect(() => {
    if (selectedCategory !== 'general' || appVersion !== '…') return
    let active = true
    void backend.api
      .getAppVersion()
      .then((version) => {
        if (active) setAppVersion(version)
      })
      .catch(() => {
        if (active) setAppVersion(t('common.unavailable'))
      })
    return () => {
      active = false
    }
  }, [backend, selectedCategory, appVersion, t])

  useEffect(() => {
    let active = true
    const revision = baselineRevision.current
    void backend.api
      .getSettings()
      .then((stored) => {
        if (!active) return
        if (revision === baselineRevision.current) {
          const next = makeLocal(stored)
          persistedRef.current = next
          setLanguage(next.language)
          setPersisted(() => next)
        }
        setBaselineLoaded(true)
      })
      .catch((error) => {
        if (active) setActionError(t('settings.error.read', { error: String(error) }))
      })
    return () => {
      active = false
    }
  }, [backend, t])

  // Feedback-loop guard (Vue ignorePropSync): our own live-preview pushes into
  // the store must not reset local, external store changes do.
  useEffect(() => {
    if (!settings || settings === ownPreview.current) return
    const next = makeLocal(settings)
    localRef.current = next
    setLanguage(next.language)
    setLocal(next)
    persistedRef.current = next
    setPersisted(next)
    setPaletteInputs({})
    setModerationResetKey((current) => current + 1)
  }, [settings])

  /** App settings preview immediately; a section save advances only its persisted fields. */
  const patch = (mutate: (draft: EditableSettings) => void) => {
    const draft = makeLocal(localRef.current)
    mutate(draft)
    localRef.current = draft
    setLocal(draft)
    setLanguage(draft.language)
    const preview = makeLocal(draft)
    ownPreview.current = preview
    settingsStore.set(preview)
  }

  const saveAll = useCallback(async (): Promise<boolean> => {
    if (globalSavingRef.current || !baselineLoaded || invalidPalette || invalidModerationButtons)
      return false
    globalSavingRef.current = true
    setGlobalSaving(true)
    setSaveError('')
    let savedEverything = true
    try {
      if (appDirty.size) {
        const snapshot = makeLocal(localRef.current)
        try {
          await backend.api.saveSettings(snapshot)
          baselineRevision.current++
          persistedRef.current = snapshot
          setPersisted(snapshot)
          if (JSON.stringify(makeLocal(localRef.current)) !== JSON.stringify(snapshot))
            savedEverything = false
        } catch (error) {
          savedEverything = false
          setSaveError(error instanceof Error ? error.message : String(error))
        }
      }
      for (const controller of [...controllersRef.current.values()]) {
        if (!controller.dirty) continue
        if (!(await controller.save())) savedEverything = false
      }
    } finally {
      globalSavingRef.current = false
      setGlobalSaving(false)
    }
    if (!savedEverything) setSaveError((current) => current || t('settings.error.save'))
    return savedEverything
  }, [appDirty, backend, baselineLoaded, invalidModerationButtons, invalidPalette, t])

  const selectTheme = (value: AppSettings['theme']) => {
    const current = localRef.current
    if (value === current.theme) return
    setPaletteInputs({})
    patch((draft) => {
      if (value === 'custom') draft.customPalette = customPaletteFor(current)
      draft.theme = value
    })
  }

  const selectThemeMode = (mode: AppSettings['themeMode']) => {
    if (mode === localRef.current.themeMode) return
    patch((draft) => {
      draft.themeMode = mode
    })
  }

  const editPalette = (key: keyof CustomPalette, value: string) => {
    const color =
      !value.trim() && !Object.hasOwn(DEFAULT_CUSTOM_PALETTE, key)
        ? undefined
        : normalizePaletteField(key, value)
    setPaletteInputs((inputs) => ({ ...inputs, [key]: { value, invalid: color === null } }))
    if (color === null || color === localRef.current.customPalette?.[key]) return
    patch((draft) => {
      draft.customPalette = { ...(draft.customPalette ?? DEFAULT_CUSTOM_PALETTE), [key]: color }
    })
  }

  const resetPalette = () => {
    setPaletteInputs({})
    patch((draft) => {
      draft.customPalette = DEFAULT_CUSTOM_PALETTE
    })
  }

  const discardAll = useCallback(() => {
    const next = makeLocal(persistedRef.current)
    localRef.current = next
    setLocal(next)
    setLanguage(next.language)
    ownPreview.current = next
    settingsStore.set(next)
    setSaveError('')
    setModerationResetKey((current) => current + 1)
    for (const controller of controllersRef.current.values()) {
      if (controller.dirty) controller.discard()
    }
  }, [])

  const saveAllRef = useRef(saveAll)
  saveAllRef.current = saveAll
  const discardAllRef = useRef(discardAll)
  discardAllRef.current = discardAll

  useEffect(
    () =>
      bindSettingsSession({
        save: () => saveAllRef.current(),
        discard: () => discardAllRef.current(),
      }),
    [],
  )

  useEffect(() => {
    syncSettingsSession(dirtySections.size > 0, globalSaving)
  }, [dirtySections.size, globalSaving])

  const appFooter = (section: AppSettingsSectionId) => (
    <SettingsFooter sectionId={section} dirty={appDirty.has(section)} saving={globalSaving} />
  )

  const overlayUrl = useMemo(() => buildOverlayUrl(local.overlay), [local.overlay])

  const copyOverlayUrl = () => {
    setActionError('')
    void backend.api.copyText({ text: overlayUrl }).catch((error) => {
      setActionError(t('settings.error.copyOverlayUrl', { error: String(error) }))
    })
  }

  const finishRecording = (combo: string | null) => {
    const action = recordingAction
    setRecordingAction(null)
    if (combo === null || action === null) return
    patch((draft) => {
      draft.hotkeys[action] = combo
    })
  }

  const checkUpdates = () => {
    if (checkingUpdates) return
    setActionError('')
    setCheckingUpdates(true)
    void backend.api
      .checkForUpdate()
      .catch((error) => setActionError(t('settings.error.checkUpdates', { error: String(error) })))
      .finally(() => setCheckingUpdates(false))
  }

  return (
    <div
      style={{
        flexGrow: 1,
        minHeight: 0,
        position: 'relative',
        display: 'flex',
        flexDirection: 'column',
        backgroundColor: theme.bg,
      }}
    >
      <SettingsPanelHeader
        narrow={narrow}
        query={query}
        dirtyCount={dirtySections.size}
        globalSaving={globalSaving}
        baselineLoaded={baselineLoaded}
        invalidPalette={invalidPalette}
        invalidModerationButtons={invalidModerationButtons}
        saveError={saveError}
        actionError={actionError}
        searchRef={searchRef}
        onQueryChange={setQuery}
        onClearQuery={clearQuery}
        canSubmitSearch={selectedCategory !== null}
        onSearchSubmit={() => {
          if (selectedCategory) selectCategory(selectedCategory)
        }}
        onDiscard={discardAll}
        onSave={() => void saveAll()}
      />
      <div
        style={{
          flexGrow: 1,
          minHeight: 0,
          display: 'flex',
          flexDirection: narrow ? 'column' : 'row',
        }}
      >
        <SettingsCategoryNav
          narrow={narrow}
          search={search}
          selectedCategory={selectedCategory}
          dirtySections={dirtySections}
          query={query}
          navRefs={navRefs}
          onSelect={selectCategory}
        />
        <div
          testId="settings-content"
          ref={contentRef}
          style={{
            flexGrow: 1,
            minWidth: 0,
            minHeight: 0,
            overflowY: 'scroll',
            scrollbarColor: theme.scrollbar,
            scrollbarWidth: 4,
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
          }}
        >
          <div
            style={{
              width: '100%',
              maxWidth: 760,
              padding: narrow ? 12 : 24,
              paddingBottom: 48,
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
            }}
          >
            {!search.sections.length ? <SettingsSearchEmptyState /> : null}
            <SettingsSectionContext.Provider value={visibility}>
              <SettingsSaveRegistryContext.Provider value={saveRegistry}>
                <SettingsDirtyReporterContext.Provider value={reportDirty}>
                  <SettingsPanelSections
                    local={local}
                    patch={patch}
                    appFooter={appFooter}
                    sliderWidth={sliderWidth}
                    paletteInputs={paletteInputs}
                    invalidPalette={invalidPalette}
                    selectTheme={selectTheme}
                    selectThemeMode={selectThemeMode}
                    editPalette={editPalette}
                    resetPalette={resetPalette}
                    overlayUrl={overlayUrl}
                    copyOverlayUrl={copyOverlayUrl}
                    appVersion={appVersion}
                    checkingUpdates={checkingUpdates}
                    onCheckUpdates={checkUpdates}
                    moderationResetKey={moderationResetKey}
                    onModerationInvalidChange={setInvalidModerationButtons}
                    recordingAction={recordingAction}
                    setRecordingAction={setRecordingAction}
                  />
                </SettingsDirtyReporterContext.Provider>
              </SettingsSaveRegistryContext.Provider>
            </SettingsSectionContext.Provider>
          </div>
        </div>
      </div>
      {recordingAction !== null ? <HotkeyRecordingCapture onFinish={finishRecording} /> : null}
      <SettingsLeaveDialog />
    </div>
  )
}
