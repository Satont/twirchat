import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import type { MessageKey } from '../../../../i18n'
import type {
  ChatterinoImportCategory,
  ChatterinoImportMode,
  ChatterinoImportPreview,
  ChatterinoImportResult,
  ChatterinoImportSource,
  ChatterinoSourceFiles,
  DetectedChatterinoSource,
} from '../../../../services/chatterino-import'
import { sanitizeDisplayText } from '../../../../views/shared/utils/display-text'
import { useBackend } from '../../../backend-context'
import { useT } from '../../../hooks/use-translation'
import { runChatterinoImport } from '../../../state/chatterino-import'
import { withAlpha } from '../../../theme'
import { useTheme } from '../../../theme-context'
import { SettingsFooter } from '../../settings/SettingsLayout'
import { ActionButton, FormError, FormField, FormInput } from '../../ui/Forms/Form'
import { Icon } from '../../ui/Icons/Icon'
import { Text } from '../../ui/Texts/Text'

type SourceTab = 'folder' | 'json'

const CATEGORY_LABEL_KEYS: Record<ChatterinoImportCategory, MessageKey> = {
  appearance: 'migrationSettings.category.appearance',
  moderation: 'migrationSettings.category.moderation',
  rules: 'migrationSettings.category.rules',
  commands: 'migrationSettings.category.commands',
  emotes: 'migrationSettings.category.emotes',
  notifications: 'migrationSettings.category.notifications',
  similarity: 'migrationSettings.category.similarity',
  pause: 'migrationSettings.category.pause',
  'streamer-mode': 'migrationSettings.category.streamer-mode',
  logging: 'migrationSettings.category.logging',
  'image-uploader': 'migrationSettings.category.image-uploader',
  streamlink: 'migrationSettings.category.streamlink',
  translation: 'migrationSettings.category.translation',
  hotkeys: 'migrationSettings.category.hotkeys',
  channels: 'migrationSettings.category.channels',
}

const PATH_PLACEHOLDER =
  process.platform === 'win32'
    ? 'C:\\Users\\You\\AppData\\Roaming\\Chatterino2'
    : process.platform === 'darwin'
      ? '~/Library/Application Support/chatterino'
      : '~/.local/share/chatterino'

function fileNamesFor(files: ChatterinoSourceFiles): string[] {
  const list: string[] = []
  if (files.settings) list.push('settings.json')
  if (files.commands) list.push('commands.json')
  if (files.windowLayout) list.push('window-layout.json')
  return list
}

function formatError(cause: unknown): string {
  return sanitizeDisplayText(cause instanceof Error ? cause.message : String(cause))
}

export function ChatterinoMigrationSettings() {
  const { api } = useBackend()
  const theme = useTheme()
  const { t } = useT()

  const [sourceTab, setSourceTab] = useState<SourceTab>('folder')
  const [sources, setSources] = useState<DetectedChatterinoSource[]>([])
  const [scanning, setScanning] = useState(false)
  const [pathInput, setPathInput] = useState('')
  const [jsonInput, setJsonInput] = useState('')
  const [activeSource, setActiveSource] = useState<ChatterinoImportSource | null>(null)
  const [inspecting, setInspecting] = useState(false)
  const [preview, setPreview] = useState<ChatterinoImportPreview | null>(null)
  const [selected, setSelected] = useState<ReadonlySet<ChatterinoImportCategory>>(new Set())
  const [mode, setMode] = useState<ChatterinoImportMode>('merge')
  const [importing, setImporting] = useState(false)
  const [result, setResult] = useState<ChatterinoImportResult | null>(null)
  const [error, setError] = useState('')
  const mountedRef = useRef(true)
  const inspectSeqRef = useRef(0)

  const inspectSource = useCallback(
    async (source: ChatterinoImportSource) => {
      const normalized: ChatterinoImportSource | null =
        source.kind === 'path'
          ? source.path.trim()
            ? { kind: 'path', path: source.path.trim() }
            : null
          : source.json.trim()
            ? {
                kind: 'json',
                json: source.json.trim(),
                ...(source.label ? { label: source.label } : {}),
              }
            : null
      if (!normalized) return
      const seq = ++inspectSeqRef.current
      setInspecting(true)
      setError('')
      setResult(null)
      setActiveSource(normalized)
      try {
        const nextPreview = await api.previewChatterinoImport({ source: normalized })
        if (!mountedRef.current || seq !== inspectSeqRef.current) return
        setPreview(nextPreview)
        setSelected(
          new Set(nextPreview.categories.filter((cat) => cat.available).map((cat) => cat.id)),
        )
      } catch (cause) {
        if (!mountedRef.current || seq !== inspectSeqRef.current) return
        setPreview(null)
        setSelected(new Set())
        setError(t('migrationSettings.errorPreview', { error: formatError(cause) }))
      } finally {
        if (mountedRef.current && seq === inspectSeqRef.current) {
          setInspecting(false)
        }
      }
    },
    [api, t],
  )

  const pasteJsonFromClipboard = useCallback(async () => {
    setError('')
    try {
      const text = (await api.readClipboard()).trim()
      if (!mountedRef.current) return
      if (!text) {
        setError(t('migrationSettings.clipboardEmpty'))
        return
      }
      setJsonInput(text)
      await inspectSource({ kind: 'json', json: text, label: 'Clipboard JSON' })
    } catch (cause) {
      if (!mountedRef.current) return
      setError(t('migrationSettings.errorClipboard', { error: formatError(cause) }))
    }
  }, [api, inspectSource, t])

  const rescanSources = useCallback(async () => {
    setScanning(true)
    setError('')
    try {
      const detected = await api.detectChatterinoSources()
      if (!mountedRef.current) return
      setSources(detected)
    } catch (cause) {
      if (!mountedRef.current) return
      setError(t('migrationSettings.errorDetect', { error: formatError(cause) }))
    } finally {
      if (mountedRef.current) setScanning(false)
    }
  }, [api, t])

  useEffect(() => {
    mountedRef.current = true
    let active = true
    void (async () => {
      try {
        const detected = await api.detectChatterinoSources()
        if (!active || !mountedRef.current) return
        setSources(detected)
        if (detected[0]) {
          setPathInput(detected[0].path)
          await inspectSource({ kind: 'path', path: detected[0].path })
        }
      } catch (cause) {
        if (!active || !mountedRef.current) return
        setError(t('migrationSettings.errorDetect', { error: formatError(cause) }))
      }
    })().catch(() => {})
    return () => {
      active = false
      mountedRef.current = false
    }
  }, [api, inspectSource, t])

  const availableCategories = useMemo(
    () => preview?.categories.filter((cat) => cat.available) ?? [],
    [preview],
  )
  const unavailableCategories = useMemo(
    () => preview?.categories.filter((cat) => !cat.available) ?? [],
    [preview],
  )

  const toggleCategory = (id: ChatterinoImportCategory) => {
    setSelected((current) => {
      const next = new Set(current)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }

  const selectAll = () => {
    setSelected(new Set(availableCategories.map((cat) => cat.id)))
  }

  const selectNone = () => {
    setSelected(new Set())
  }

  const performImport = async () => {
    if (!preview || !activeSource || selected.size === 0 || importing) return
    setImporting(true)
    setError('')
    setResult(null)
    try {
      const importResult = await runChatterinoImport(api, {
        source: activeSource,
        categories: [...selected],
        mode,
      })
      if (!mountedRef.current) return
      setResult(importResult)
    } catch (cause) {
      if (!mountedRef.current) return
      setError(t('migrationSettings.errorImport', { error: formatError(cause) }))
    } finally {
      if (mountedRef.current) setImporting(false)
    }
  }

  const busy = scanning || inspecting || importing

  return (
    <div
      testId="chatterino-migration-settings"
      style={{ display: 'flex', flexDirection: 'column', gap: 16, minWidth: 0 }}
    >
      <Text style={{ fontSize: 12, color: theme.text2 }}>{t('migrationSettings.intro')}</Text>

      {/* Source mode switcher */}
      <div style={{ display: 'flex', flexDirection: 'row', gap: 8, flexWrap: 'wrap' }}>
        <ActionButton
          testId="chatterino-source-mode-folder"
          primary={sourceTab === 'folder'}
          disabled={busy}
          onClick={() => setSourceTab('folder')}
        >
          {t('migrationSettings.sourceModeFolder')}
        </ActionButton>
        <ActionButton
          testId="chatterino-source-mode-json"
          icon="code"
          primary={sourceTab === 'json'}
          disabled={busy}
          onClick={() => setSourceTab('json')}
        >
          {t('migrationSettings.sourceModeJson')}
        </ActionButton>
      </div>

      {sourceTab === 'folder' ? (
        <>
          {/* Detected installations */}
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, minWidth: 0 }}>
            <div
              style={{
                display: 'flex',
                flexDirection: 'row',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 8,
              }}
            >
              <Text style={{ fontSize: 12, fontWeight: 600, color: theme.text }}>
                {t('migrationSettings.detectedTitle')}
              </Text>
              <ActionButton
                testId="chatterino-rescan-button"
                icon="refresh"
                disabled={busy}
                onClick={() => {
                  void rescanSources().catch(() => {})
                }}
              >
                {scanning ? t('migrationSettings.scanning') : t('migrationSettings.rescan')}
              </ActionButton>
            </div>

            {sources.length === 0 ? (
              <div
                style={{
                  padding: 12,
                  borderRadius: 8,
                  borderWidth: 1,
                  borderColor: theme.border,
                  backgroundColor: theme.surface2,
                }}
              >
                <Text style={{ fontSize: 12, color: theme.text2 }}>
                  {scanning ? t('migrationSettings.scanning') : t('migrationSettings.noDetected')}
                </Text>
              </div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {sources.map((source) => {
                  const isSelected =
                    (activeSource?.kind === 'path' && activeSource.path === source.path) ||
                    (preview?.sourceKind === 'directory' &&
                      preview.settingsDir === source.settingsDir)
                  const fileNames = fileNamesFor(source.files)
                  return (
                    <div
                      key={source.id}
                      testId={`chatterino-source-${source.clientKind}`}
                      tabIndex={0}
                      onClick={() => {
                        if (busy) return
                        setPathInput(source.path)
                        void inspectSource({ kind: 'path', path: source.path }).catch(() => {})
                      }}
                      onKeyDown={(event) => {
                        if (!busy && (event.key === 'enter' || event.key === 'space')) {
                          event.preventDefault()
                          setPathInput(source.path)
                          void inspectSource({ kind: 'path', path: source.path }).catch(() => {})
                        }
                      }}
                      style={{
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 6,
                        padding: 12,
                        borderRadius: 9,
                        borderWidth: 1,
                        borderColor: isSelected ? theme.accent.primary : theme.border,
                        backgroundColor: isSelected ? theme.accent.tint12 : theme.surface2,
                        cursor: busy ? 'default' : 'pointer',
                        hover: busy
                          ? {}
                          : { backgroundColor: isSelected ? theme.accent.tint12 : theme.fillHover },
                      }}
                    >
                      <div
                        style={{
                          display: 'flex',
                          flexDirection: 'row',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: 8,
                          flexWrap: 'wrap',
                        }}
                      >
                        <div
                          style={{
                            display: 'flex',
                            flexDirection: 'row',
                            alignItems: 'center',
                            gap: 8,
                          }}
                        >
                          <div
                            style={{
                              paddingTop: 2,
                              paddingBottom: 2,
                              paddingLeft: 8,
                              paddingRight: 8,
                              borderRadius: 999,
                              backgroundColor: theme.accent.tint25,
                            }}
                          >
                            <Text
                              style={{ fontSize: 11, fontWeight: 700, color: theme.accent.primary }}
                            >
                              {source.clientLabel}
                            </Text>
                          </div>
                          {fileNames.map((fileName) => (
                            <div
                              key={fileName}
                              style={{
                                paddingTop: 2,
                                paddingBottom: 2,
                                paddingLeft: 6,
                                paddingRight: 6,
                                borderRadius: 4,
                                backgroundColor: theme.fill,
                                borderWidth: 1,
                                borderColor: theme.border,
                              }}
                            >
                              <Text style={{ fontSize: 10, color: theme.text2 }}>{fileName}</Text>
                            </div>
                          ))}
                        </div>
                        {isSelected ? (
                          <Icon name="check" size={14} color={theme.accent.primary} />
                        ) : null}
                      </div>
                      <Text
                        style={{
                          fontSize: 11,
                          color: theme.text2,
                          whiteSpace: 'nowrap',
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                        }}
                      >
                        {sanitizeDisplayText(source.path)}
                      </Text>
                    </div>
                  )
                })}
              </div>
            )}
          </div>

          {/* Custom path (folder or exported .json file) */}
          <FormField
            label={t('migrationSettings.customPathLabel')}
            hint={t('migrationSettings.customPathHint')}
          >
            <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 8 }}>
              <div style={{ flexGrow: 1, minWidth: 0 }}>
                <FormInput
                  testId="chatterino-custom-path-input"
                  value={pathInput}
                  onChange={setPathInput}
                  onSubmit={() => {
                    if (!busy && pathInput.trim()) {
                      void inspectSource({ kind: 'path', path: pathInput }).catch(() => {})
                    }
                  }}
                  placeholder={PATH_PLACEHOLDER}
                />
              </div>
              <ActionButton
                testId="chatterino-inspect-button"
                disabled={busy || !pathInput.trim()}
                onClick={() => {
                  void inspectSource({ kind: 'path', path: pathInput }).catch(() => {})
                }}
              >
                {inspecting ? t('migrationSettings.inspecting') : t('migrationSettings.inspect')}
              </ActionButton>
            </div>
          </FormField>
        </>
      ) : (
        <FormField
          label={t('migrationSettings.jsonInputLabel')}
          hint={t('migrationSettings.jsonInputHint')}
        >
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, minWidth: 0 }}>
            <FormInput
              testId="chatterino-json-input"
              multiline
              value={jsonInput}
              onChange={setJsonInput}
              placeholder={t('migrationSettings.jsonPlaceholder')}
            />
            <div style={{ display: 'flex', flexDirection: 'row', gap: 8, flexWrap: 'wrap' }}>
              <ActionButton
                testId="chatterino-paste-clipboard-button"
                icon="copy"
                disabled={busy}
                onClick={() => {
                  void pasteJsonFromClipboard().catch(() => {})
                }}
              >
                {t('migrationSettings.pasteClipboard')}
              </ActionButton>
              <ActionButton
                testId="chatterino-inspect-json-button"
                primary
                disabled={busy || !jsonInput.trim()}
                onClick={() => {
                  void inspectSource({ kind: 'json', json: jsonInput, label: 'Pasted JSON' }).catch(
                    () => {},
                  )
                }}
              >
                {inspecting ? t('migrationSettings.inspecting') : t('migrationSettings.inspect')}
              </ActionButton>
            </div>
          </div>
        </FormField>
      )}

      <FormError>{error}</FormError>

      {/* Dry-run preview & category checklist */}
      {preview ? (
        <div
          testId="chatterino-import-preview"
          style={{
            display: 'flex',
            flexDirection: 'column',
            gap: 14,
            padding: 14,
            borderRadius: 10,
            borderWidth: 1,
            borderColor: theme.border,
            backgroundColor: theme.surface2,
          }}
        >
          {/* Detected client header + file chips */}
          <div
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 8,
              flexWrap: 'wrap',
            }}
          >
            <Text style={{ fontSize: 13, fontWeight: 700, color: theme.text }}>
              {t('migrationSettings.detectedClient', { client: preview.clientLabel })}
            </Text>
            <div style={{ display: 'flex', flexDirection: 'row', gap: 6, flexWrap: 'wrap' }}>
              {preview.bundleFormat ? (
                <div
                  style={{
                    paddingTop: 2,
                    paddingBottom: 2,
                    paddingLeft: 8,
                    paddingRight: 8,
                    borderRadius: 999,
                    backgroundColor: theme.accent.tint25,
                  }}
                >
                  <Text style={{ fontSize: 10, fontWeight: 600, color: theme.accent.primary }}>
                    {t('migrationSettings.bundleFormatBadge', {
                      format: sanitizeDisplayText(preview.bundleFormat),
                    })}
                  </Text>
                </div>
              ) : null}
              {fileNamesFor(preview.files).map((fileName) => (
                <div
                  key={fileName}
                  style={{
                    paddingTop: 2,
                    paddingBottom: 2,
                    paddingLeft: 7,
                    paddingRight: 7,
                    borderRadius: 999,
                    backgroundColor: theme.fill,
                    borderWidth: 1,
                    borderColor: theme.border,
                  }}
                >
                  <Text style={{ fontSize: 10, color: theme.text2 }}>{fileName}</Text>
                </div>
              ))}
            </div>
          </div>

          {/* Merge vs Replace mode selector */}
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            <Text style={{ fontSize: 12, fontWeight: 600, color: theme.text }}>
              {t('migrationSettings.modeLabel')}
            </Text>
            <div style={{ display: 'flex', flexDirection: 'row', gap: 8, flexWrap: 'wrap' }}>
              <ActionButton
                testId="chatterino-mode-merge"
                primary={mode === 'merge'}
                disabled={busy}
                onClick={() => setMode('merge')}
              >
                {t('migrationSettings.modeMerge')}
              </ActionButton>
              <ActionButton
                testId="chatterino-mode-replace"
                primary={mode === 'replace'}
                disabled={busy}
                onClick={() => setMode('replace')}
              >
                {t('migrationSettings.modeReplace')}
              </ActionButton>
            </div>
            <Text style={{ fontSize: 11, color: theme.text2 }}>
              {mode === 'merge'
                ? t('migrationSettings.modeMergeHint')
                : t('migrationSettings.modeReplaceHint')}
            </Text>
          </div>

          {/* Category checklist */}
          {availableCategories.length === 0 ? (
            <Text style={{ fontSize: 12, color: theme.text2 }}>
              {t('migrationSettings.emptyPreview')}
            </Text>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div
                style={{
                  display: 'flex',
                  flexDirection: 'row',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 8,
                  flexWrap: 'wrap',
                }}
              >
                <div
                  style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 8 }}
                >
                  <Text style={{ fontSize: 12, fontWeight: 600, color: theme.text }}>
                    {t('migrationSettings.categoriesTitle')}
                  </Text>
                  <Text style={{ fontSize: 11, color: theme.text2 }}>
                    {t('migrationSettings.selectedCount', {
                      selected: selected.size,
                      total: availableCategories.length,
                    })}
                  </Text>
                </div>
                <div style={{ display: 'flex', flexDirection: 'row', gap: 6 }}>
                  <ActionButton disabled={busy} onClick={selectAll}>
                    {t('migrationSettings.selectAll')}
                  </ActionButton>
                  <ActionButton disabled={busy} onClick={selectNone}>
                    {t('migrationSettings.selectNone')}
                  </ActionButton>
                </div>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                {availableCategories.map((category) => {
                  const checked = selected.has(category.id)
                  return (
                    <div
                      key={category.id}
                      testId={`chatterino-category-${category.id}`}
                      tabIndex={0}
                      role="checkbox"
                      aria-checked={checked}
                      onClick={() => {
                        if (!busy) toggleCategory(category.id)
                      }}
                      onKeyDown={(event) => {
                        if (!busy && (event.key === 'enter' || event.key === 'space')) {
                          event.preventDefault()
                          toggleCategory(category.id)
                        }
                      }}
                      style={{
                        display: 'flex',
                        flexDirection: 'row',
                        alignItems: 'flex-start',
                        gap: 10,
                        padding: 10,
                        borderRadius: 8,
                        borderWidth: 1,
                        borderColor: checked ? theme.accent.tint25 : theme.border,
                        backgroundColor: checked ? theme.accent.tint12 : theme.surface,
                        cursor: busy ? 'default' : 'pointer',
                        hover: busy
                          ? {}
                          : { backgroundColor: checked ? theme.accent.tint12 : theme.fillHover },
                      }}
                    >
                      <div
                        style={{
                          width: 18,
                          height: 18,
                          marginTop: 1,
                          borderRadius: 5,
                          borderWidth: 1,
                          borderColor: checked ? theme.accent.primary : theme.border,
                          backgroundColor: checked ? theme.accent.primary : theme.surface2,
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                          flexShrink: 0,
                        }}
                      >
                        {checked ? (
                          <Icon name="check" size={12} color={theme.accent.onPrimary} />
                        ) : null}
                      </div>
                      <div
                        style={{
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 3,
                          flexGrow: 1,
                          minWidth: 0,
                        }}
                      >
                        <div
                          style={{
                            display: 'flex',
                            flexDirection: 'row',
                            alignItems: 'center',
                            gap: 8,
                          }}
                        >
                          <Text style={{ fontSize: 12, fontWeight: 600, color: theme.text }}>
                            {t(CATEGORY_LABEL_KEYS[category.id])}
                          </Text>
                          <div
                            style={{
                              paddingTop: 1,
                              paddingBottom: 1,
                              paddingLeft: 6,
                              paddingRight: 6,
                              borderRadius: 999,
                              backgroundColor: theme.fill,
                            }}
                          >
                            <Text style={{ fontSize: 10, fontWeight: 600, color: theme.text2 }}>
                              {String(category.itemCount)}
                            </Text>
                          </div>
                        </div>
                        {category.details.length > 0 ? (
                          <Text style={{ fontSize: 11, color: theme.text2 }}>
                            {category.details.join(' · ')}
                          </Text>
                        ) : null}
                        {category.warnings.map((warning) => (
                          <Text
                            key={`${category.id}:${warning}`}
                            style={{ fontSize: 11, color: theme.text2 }}
                          >
                            {`• ${sanitizeDisplayText(warning)}`}
                          </Text>
                        ))}
                      </div>
                    </div>
                  )
                })}
              </div>

              {unavailableCategories.length > 0 ? (
                <Text style={{ fontSize: 11, color: theme.text2 }}>
                  {t('migrationSettings.notFoundCategories', {
                    list: unavailableCategories
                      .map((category) => t(CATEGORY_LABEL_KEYS[category.id]))
                      .join(', '),
                  })}
                </Text>
              ) : null}
            </div>
          )}

          {preview.warnings.length > 0 ? (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
              {preview.warnings.map((warning) => (
                <Text key={`preview:${warning}`} style={{ fontSize: 11, color: theme.dangerText }}>
                  {`• ${sanitizeDisplayText(warning)}`}
                </Text>
              ))}
            </div>
          ) : null}

          {/* Privacy notice + CTA */}
          <div
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 12,
              flexWrap: 'wrap',
              paddingTop: 8,
              borderTopWidth: 1,
              borderColor: theme.hairline,
            }}
          >
            <div
              style={{
                display: 'flex',
                flexDirection: 'row',
                alignItems: 'center',
                gap: 6,
                flexGrow: 1,
                minWidth: 0,
              }}
            >
              <Icon name="lock" size={13} color={theme.text2} />
              <Text style={{ fontSize: 11, color: theme.text2 }}>
                {t('migrationSettings.privacyNotice')}
              </Text>
            </div>
            <ActionButton
              testId="chatterino-run-import-button"
              primary
              icon="download"
              disabled={busy || selected.size === 0}
              onClick={() => {
                void performImport().catch(() => {})
              }}
            >
              {importing
                ? t('migrationSettings.importing')
                : t('migrationSettings.importButton', { count: selected.size })}
            </ActionButton>
          </div>
        </div>
      ) : null}

      {/* Result banner */}
      {result ? (
        <div
          testId="chatterino-import-result"
          style={{
            display: 'flex',
            flexDirection: 'column',
            gap: 8,
            padding: 12,
            borderRadius: 9,
            borderWidth: 1,
            borderColor: withAlpha(theme.accent.primary, 0.45),
            backgroundColor: theme.accent.tint12,
          }}
        >
          <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            <Icon name="check" size={15} color={theme.accent.primary} />
            <Text style={{ fontSize: 13, fontWeight: 700, color: theme.text }}>
              {t('migrationSettings.successTitle', { client: result.clientLabel })}
            </Text>
          </div>
          <Text style={{ fontSize: 12, color: theme.text2 }}>
            {t('migrationSettings.successApplied')}
          </Text>
          <div style={{ display: 'flex', flexDirection: 'row', gap: 6, flexWrap: 'wrap' }}>
            {result.importedCategories.map((category) => (
              <div
                key={category}
                style={{
                  paddingTop: 2,
                  paddingBottom: 2,
                  paddingLeft: 8,
                  paddingRight: 8,
                  borderRadius: 999,
                  backgroundColor: theme.surface,
                  borderWidth: 1,
                  borderColor: theme.border,
                }}
              >
                <Text style={{ fontSize: 11, color: theme.text }}>
                  {`${t(CATEGORY_LABEL_KEYS[category])} (${result.counts[category] ?? 0})`}
                </Text>
              </div>
            ))}
          </div>
          {result.warnings.length > 0 ? (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 3, paddingTop: 4 }}>
              <Text style={{ fontSize: 11, fontWeight: 600, color: theme.text }}>
                {t('migrationSettings.warningsTitle')}
              </Text>
              {result.warnings.map((warning) => (
                <Text key={`result:${warning}`} style={{ fontSize: 11, color: theme.text2 }}>
                  {`• ${sanitizeDisplayText(warning)}`}
                </Text>
              ))}
            </div>
          ) : null}
        </div>
      ) : null}

      <SettingsFooter sectionId="chatterino-import" dirty={false} saving={importing} />
    </div>
  )
}
