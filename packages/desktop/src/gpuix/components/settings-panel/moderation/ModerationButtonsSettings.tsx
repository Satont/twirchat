import {
  cloneModerationButtons,
  createModerationButton,
  DEFAULT_MODERATION_BUTTONS,
  DEFAULT_WARN_REASON,
  formatModerationDuration,
  MAX_MODERATION_BUTTON_LABEL_LENGTH,
  MAX_MODERATION_BUTTON_REASON_LENGTH,
  MAX_MODERATION_BUTTONS,
  MODERATION_BUTTON_ACTIONS,
  MODERATION_TIMEOUT_PRESETS,
  type ModerationButtonAction,
  type ModerationButtonConfig,
} from '@twirchat/shared/moderation-buttons'
import { TWITCH_TIMEOUT } from '@twirchat/shared/moderation-timeout'
import { useEffect, useState } from 'react'

import type { MessageKey } from '../../../../i18n'
import { useT } from '../../../hooks/use-translation'
import { moderationButtonAccentColor, moderationButtonIcon } from '../../../moderation-buttons'
import { useTextInputFocusTracking } from '../../../state/focus'
import { readableOn, withAlpha } from '../../../theme'
import { useTheme } from '../../../theme/context'
import { MessageModerationButtons } from '../../MessageModerationButtons'
import { ActionButton } from '../../ui/Forms/Form'
import { Switch } from '../../ui/Forms/Switch'
import { Icon } from '../../ui/Icons/Icon'
import { Text } from '../../ui/Texts/Text'

const ACTION_LABEL_KEYS: Record<ModerationButtonAction, MessageKey> = {
  ban: 'settings.moderation.action.ban',
  timeout: 'settings.moderation.action.timeout',
  warn: 'settings.moderation.action.warn',
  delete_message: 'settings.moderation.action.delete_message',
  unban: 'settings.moderation.action.unban',
}

interface ModerationButtonsSettingsProps {
  enabled: boolean
  buttons: readonly ModerationButtonConfig[]
  onChange: (buttons: ModerationButtonConfig[]) => void
  onInvalidChange: (invalid: boolean) => void
}

function parseTimeoutSeconds(raw: string): number | null {
  const trimmed = raw.trim()
  if (!/^\d+$/u.test(trimmed)) return null
  const value = Number(trimmed)
  if (
    !Number.isSafeInteger(value) ||
    value < TWITCH_TIMEOUT.minSeconds ||
    value > TWITCH_TIMEOUT.maxSeconds
  ) {
    return null
  }
  return value
}

function nextButtonId(prefix: string, existing: readonly ModerationButtonConfig[]): string {
  const ids = new Set(existing.map((button) => button.id))
  if (!ids.has(prefix)) return prefix
  let suffix = 2
  while (ids.has(`${prefix}-${suffix}`)) suffix++
  return `${prefix}-${suffix}`
}

function switchButtonAction(
  button: ModerationButtonConfig,
  nextAction: ModerationButtonAction,
): ModerationButtonConfig {
  if (button.action === nextAction) return button
  const existingReason =
    button.action === 'ban' || button.action === 'timeout' || button.action === 'warn'
      ? button.reason
      : undefined
  const autoTimeoutLabel =
    nextAction === 'timeout'
      ? button.label || '5m'
      : button.action === 'timeout' &&
          button.label === formatModerationDuration(button.durationSeconds)
        ? undefined
        : button.label
  return createModerationButton(nextAction, {
    id: button.id,
    enabled: button.enabled,
    label: autoTimeoutLabel,
    durationSeconds: nextAction === 'timeout' ? 300 : undefined,
    reason: nextAction === 'warn' ? existingReason || DEFAULT_WARN_REASON : existingReason,
  })
}

function CompactInput({
  value,
  placeholder,
  width,
  flexGrow,
  invalid,
  testId,
  onChange,
}: {
  value: string
  placeholder?: string
  width?: number
  flexGrow?: number
  invalid?: boolean
  testId?: string
  onChange: (value: string) => void
}) {
  const theme = useTheme()
  const [focused, setFocused] = useState(false)
  const focusTracking = useTextInputFocusTracking(setFocused)
  return (
    <input
      testId={testId}
      value={value}
      placeholder={placeholder}
      onChange={(event) => onChange(event.value ?? '')}
      {...focusTracking}
      theme={{ caret: theme.accent.primary }}
      style={{
        ...(width !== undefined ? { width } : {}),
        ...(flexGrow !== undefined ? { flexGrow } : {}),
        minWidth: 0,
        backgroundColor: theme.surface,
        borderWidth: 1,
        borderColor: invalid ? theme.dangerText : focused ? theme.accent.primary : theme.border,
        borderRadius: 6,
        color: theme.text,
        fontSize: 12,
        paddingTop: 5,
        paddingBottom: 5,
        paddingLeft: 8,
        paddingRight: 8,
      }}
    />
  )
}

function PillOption({
  label,
  active,
  accentColor,
  testId,
  onClick,
}: {
  label: string
  active: boolean
  accentColor?: string
  testId?: string
  onClick: () => void
}) {
  const theme = useTheme()
  const activeColor = accentColor ?? theme.accent.primary
  return (
    <div
      testId={testId}
      role="button"
      tabIndex={0}
      aria-pressed={active}
      onClick={onClick}
      onKeyDown={(event) => {
        if (event.key === 'enter' || event.key === 'space') {
          event.preventDefault()
          onClick()
        }
      }}
      style={{
        paddingTop: 3,
        paddingBottom: 3,
        paddingLeft: 7,
        paddingRight: 7,
        borderRadius: 5,
        borderWidth: 1,
        borderColor: active ? activeColor : theme.border,
        backgroundColor: active ? withAlpha(activeColor, 0.16) : theme.fill,
        cursor: 'pointer',
        flexShrink: 0,
        hover: { backgroundColor: active ? withAlpha(activeColor, 0.22) : theme.fillHover },
      }}
    >
      <Text
        style={{
          fontSize: 11,
          fontWeight: active ? 600 : 500,
          color: active ? activeColor : theme.text2,
          whiteSpace: 'nowrap',
        }}
      >
        {label}
      </Text>
    </div>
  )
}

function SmallIconAction({
  label,
  icon,
  disabled,
  danger,
  testId,
  onClick,
}: {
  label: string
  icon?: 'trash'
  disabled?: boolean
  danger?: boolean
  testId?: string
  onClick: () => void
}) {
  const theme = useTheme()
  return (
    <div
      testId={testId}
      role="button"
      aria-label={label}
      tabIndex={disabled ? undefined : 0}
      onClick={() => {
        if (!disabled) onClick()
      }}
      onKeyDown={(event) => {
        if (!disabled && (event.key === 'enter' || event.key === 'space')) {
          event.preventDefault()
          onClick()
        }
      }}
      style={{
        paddingTop: 4,
        paddingBottom: 4,
        paddingLeft: 7,
        paddingRight: 7,
        borderRadius: 5,
        borderWidth: 1,
        borderColor: theme.border,
        backgroundColor: theme.fill,
        opacity: disabled ? 0.38 : 1,
        cursor: disabled ? 'default' : 'pointer',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        flexShrink: 0,
        hover: disabled ? undefined : { backgroundColor: theme.fillHover },
      }}
    >
      {icon ? (
        <Icon name={icon} size={12} color={danger ? theme.dangerText : theme.text2} />
      ) : (
        <Text
          style={{
            fontSize: 11,
            color: danger ? theme.dangerText : theme.text2,
            whiteSpace: 'nowrap',
          }}
        >
          {label}
        </Text>
      )}
    </div>
  )
}

function ModerationButtonsChatPreview({
  enabled,
  buttons,
}: {
  enabled: boolean
  buttons: readonly ModerationButtonConfig[]
}) {
  const theme = useTheme()
  const { t } = useT()
  const activeCount = buttons.filter((button) => button.enabled).length
  const authorColor = readableOn('#ef4444', theme.bg)
  const previewWords: { offset: number; text: string }[] = []
  let cursor = 0
  for (const part of t('settings.moderation.previewMessage').split(/(\s+)/u)) {
    if (!part) continue
    if (!/^\s+$/u.test(part)) {
      previewWords.push({ offset: cursor, text: part })
    }
    cursor += part.length
  }

  return (
    <div
      testId="moderation-buttons-preview"
      style={{
        display: 'flex',
        flexDirection: 'column',
        gap: 6,
        padding: 10,
        borderRadius: 10,
        backgroundColor: theme.bg,
        borderWidth: 1,
        borderColor: theme.border,
      }}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 8,
        }}
      >
        <Text style={{ fontSize: 11, fontWeight: 700, color: theme.text2 }}>
          {t('settings.moderation.previewTitle').toUpperCase()}
        </Text>
        {!enabled ? (
          <Text style={{ fontSize: 11, color: theme.text2 }}>
            {t('settings.moderation.previewHidden')}
          </Text>
        ) : activeCount === 0 ? (
          <Text style={{ fontSize: 11, color: theme.text2 }}>
            {t('settings.moderation.previewEmpty')}
          </Text>
        ) : null}
      </div>
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          flexWrap: 'wrap',
          alignItems: 'center',
          rowGap: 2,
          paddingTop: 4,
          paddingBottom: 4,
          paddingLeft: 8,
          paddingRight: 8,
          borderRadius: 6,
          backgroundColor: theme.surface,
        }}
      >
        <Text
          style={{
            fontSize: 11,
            color: theme.text2,
            whiteSpace: 'nowrap',
            marginRight: 6,
          }}
        >
          04:02 PM
        </Text>
        {enabled && activeCount > 0 ? (
          <MessageModerationButtons
            buttons={buttons}
            platform="twitch"
            fontSize={14}
            messageId="settings-preview"
            marginRight={6}
          />
        ) : null}
        <div
          style={{
            height: 16,
            paddingLeft: 4,
            paddingRight: 4,
            borderRadius: 3,
            backgroundColor: '#e005b9',
            display: 'flex',
            alignItems: 'center',
            marginRight: 4,
          }}
        >
          <Text style={{ fontSize: 10, fontWeight: 700, color: '#ffffff' }}>VIP</Text>
        </div>
        <Text style={{ fontSize: 14, fontWeight: 700, color: authorColor }}>EtoNeLexot</Text>
        <Text style={{ fontSize: 14, color: theme.text }}>: </Text>
        {previewWords.map((word, index) => (
          <Text key={word.offset} style={{ fontSize: 14, color: theme.text, whiteSpace: 'nowrap' }}>
            {index < previewWords.length - 1 ? `${word.text} ` : word.text}
          </Text>
        ))}
      </div>
    </div>
  )
}

export function ModerationButtonsSettings({
  enabled,
  buttons,
  onChange,
  onInvalidChange,
}: ModerationButtonsSettingsProps) {
  const theme = useTheme()
  const { t } = useT()
  const [durationDrafts, setDurationDrafts] = useState<Record<string, string>>({})
  const [warnReasonDrafts, setWarnReasonDrafts] = useState<Record<string, string>>({})

  const hasInvalidDuration = buttons.some((button) => {
    if (button.action !== 'timeout') return false
    const draft = durationDrafts[button.id]
    return draft !== undefined && parseTimeoutSeconds(draft) === null
  })
  const hasInvalidWarnReason = buttons.some((button) => {
    if (button.action !== 'warn') return false
    const draft = warnReasonDrafts[button.id]
    const effective = draft ?? button.reason
    return effective.trim().length === 0
  })
  const hasInvalid = hasInvalidDuration || hasInvalidWarnReason

  useEffect(() => {
    onInvalidChange(hasInvalid)
    return () => onInvalidChange(false)
  }, [hasInvalid, onInvalidChange])

  const updateButton = (
    id: string,
    mutate: (current: ModerationButtonConfig) => ModerationButtonConfig,
  ) => {
    onChange(buttons.map((button) => (button.id === id ? mutate(button) : button)))
  }

  const moveButton = (index: number, delta: number) => {
    const target = index + delta
    if (target < 0 || target >= buttons.length) return
    const next = [...buttons]
    const [item] = next.splice(index, 1)
    if (!item) return
    next.splice(target, 0, item)
    onChange(next)
  }

  const removeButton = (id: string) => {
    setDurationDrafts((current) => {
      if (!(id in current)) return current
      const next = { ...current }
      delete next[id]
      return next
    })
    setWarnReasonDrafts((current) => {
      if (!(id in current)) return current
      const next = { ...current }
      delete next[id]
      return next
    })
    onChange(buttons.filter((button) => button.id !== id))
  }

  const addButton = (
    action: ModerationButtonAction,
    options?: { prefix?: string; durationSeconds?: number; label?: string },
  ) => {
    if (buttons.length >= MAX_MODERATION_BUTTONS) return
    const id = nextButtonId(options?.prefix ?? action, buttons)
    onChange([
      ...buttons,
      createModerationButton(action, {
        id,
        enabled: true,
        durationSeconds: options?.durationSeconds,
        label: options?.label,
      }),
    ])
  }

  const resetDefaults = () => {
    setDurationDrafts({})
    setWarnReasonDrafts({})
    onChange(cloneModerationButtons(DEFAULT_MODERATION_BUTTONS))
  }

  const canAddMore = buttons.length < MAX_MODERATION_BUTTONS

  return (
    <div
      testId="moderation-buttons-editor"
      style={{
        display: 'flex',
        flexDirection: 'column',
        gap: 10,
        paddingTop: 10,
        paddingBottom: 14,
        borderBottomWidth: 1,
        borderColor: theme.border,
      }}
    >
      <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
        <Text style={{ fontSize: 13, fontWeight: 600, color: theme.text }}>
          {t('settings.moderation.buttonsTitle')}
        </Text>
        <Text style={{ fontSize: 11, color: theme.text2 }}>
          {t('settings.moderation.buttonsHint')}
        </Text>
      </div>

      <ModerationButtonsChatPreview enabled={enabled} buttons={buttons} />

      <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        {buttons.map((button, index) => {
          const accent = moderationButtonAccentColor(button.action)
          const durationValue =
            button.action === 'timeout'
              ? (durationDrafts[button.id] ?? String(button.durationSeconds))
              : ''
          const durationInvalid =
            button.action === 'timeout' && parseTimeoutSeconds(durationValue) === null
          const reasonValue =
            button.action === 'warn'
              ? (warnReasonDrafts[button.id] ?? button.reason)
              : button.action === 'ban' || button.action === 'timeout'
                ? (button.reason ?? '')
                : ''
          const warnReasonInvalid = button.action === 'warn' && reasonValue.trim().length === 0

          return (
            <div
              key={button.id}
              testId={`mod-btn-card-${button.id}`}
              style={{
                display: 'flex',
                flexDirection: 'column',
                gap: 8,
                padding: 10,
                borderRadius: 10,
                backgroundColor: theme.surface2,
                borderWidth: 1,
                borderColor: durationInvalid || warnReasonInvalid ? theme.dangerText : theme.border,
                opacity: button.enabled ? 1 : 0.65,
              }}
            >
              <div
                style={{
                  display: 'flex',
                  flexDirection: 'row',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  flexWrap: 'wrap',
                  gap: 8,
                }}
              >
                <div
                  style={{
                    display: 'flex',
                    flexDirection: 'row',
                    alignItems: 'center',
                    flexWrap: 'wrap',
                    gap: 6,
                  }}
                >
                  <div
                    style={{
                      height: 22,
                      minWidth: 22,
                      paddingLeft: button.label ? 6 : 0,
                      paddingRight: button.label ? 6 : 0,
                      borderRadius: 5,
                      borderWidth: 1,
                      borderColor: withAlpha(accent, 0.45),
                      backgroundColor: withAlpha(accent, 0.14),
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                      flexShrink: 0,
                    }}
                  >
                    {button.label ? (
                      <Text style={{ fontSize: 11, fontWeight: 700, color: accent }}>
                        {button.label}
                      </Text>
                    ) : (
                      <Icon name={moderationButtonIcon(button.action)} size={13} color={accent} />
                    )}
                  </div>
                  <div
                    style={{
                      display: 'flex',
                      flexDirection: 'row',
                      alignItems: 'center',
                      flexWrap: 'wrap',
                      gap: 4,
                    }}
                  >
                    {MODERATION_BUTTON_ACTIONS.map((action) => (
                      <PillOption
                        key={action}
                        testId={`mod-btn-action-${button.id}-${action}`}
                        label={t(ACTION_LABEL_KEYS[action])}
                        active={button.action === action}
                        accentColor={moderationButtonAccentColor(action)}
                        onClick={() => {
                          setDurationDrafts((current) => {
                            if (!(button.id in current)) return current
                            const next = { ...current }
                            delete next[button.id]
                            return next
                          })
                          setWarnReasonDrafts((current) => {
                            if (!(button.id in current)) return current
                            const next = { ...current }
                            delete next[button.id]
                            return next
                          })
                          updateButton(button.id, (current) => switchButtonAction(current, action))
                        }}
                      />
                    ))}
                  </div>
                </div>
                <div
                  style={{
                    display: 'flex',
                    flexDirection: 'row',
                    alignItems: 'center',
                    gap: 6,
                    flexShrink: 0,
                  }}
                >
                  <Switch
                    small
                    testId={`mod-btn-toggle-${button.id}`}
                    checked={button.enabled}
                    onChange={(nextEnabled) =>
                      updateButton(button.id, (current) => ({ ...current, enabled: nextEnabled }))
                    }
                  />
                  <SmallIconAction
                    testId={`mod-btn-up-${button.id}`}
                    label={t('settings.moderation.moveUp')}
                    disabled={index === 0}
                    onClick={() => moveButton(index, -1)}
                  />
                  <SmallIconAction
                    testId={`mod-btn-down-${button.id}`}
                    label={t('settings.moderation.moveDown')}
                    disabled={index === buttons.length - 1}
                    onClick={() => moveButton(index, 1)}
                  />
                  <SmallIconAction
                    testId={`mod-btn-remove-${button.id}`}
                    label={t('settings.moderation.remove')}
                    icon="trash"
                    danger
                    onClick={() => removeButton(button.id)}
                  />
                </div>
              </div>

              {button.action === 'timeout' ? (
                <div
                  style={{
                    display: 'flex',
                    flexDirection: 'row',
                    alignItems: 'center',
                    flexWrap: 'wrap',
                    gap: 6,
                  }}
                >
                  <Text
                    style={{
                      fontSize: 11,
                      color: theme.text2,
                      flexShrink: 0,
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {`${t('settings.moderation.field.duration')}:`}
                  </Text>
                  <CompactInput
                    testId={`mod-btn-duration-${button.id}`}
                    value={durationValue}
                    width={84}
                    invalid={durationInvalid}
                    placeholder="300"
                    onChange={(raw) => {
                      const parsed = parseTimeoutSeconds(raw)
                      if (parsed === null) {
                        setDurationDrafts((current) => ({ ...current, [button.id]: raw }))
                        return
                      }
                      setDurationDrafts((current) => {
                        if (!(button.id in current)) return current
                        const next = { ...current }
                        delete next[button.id]
                        return next
                      })
                      updateButton(button.id, (current) =>
                        current.action === 'timeout'
                          ? { ...current, durationSeconds: parsed }
                          : current,
                      )
                    }}
                  />
                  {MODERATION_TIMEOUT_PRESETS.map((preset) => (
                    <PillOption
                      key={preset.seconds}
                      testId={`mod-btn-preset-${button.id}-${preset.label}`}
                      label={preset.label}
                      active={!durationInvalid && button.durationSeconds === preset.seconds}
                      onClick={() => {
                        setDurationDrafts((current) => {
                          if (!(button.id in current)) return current
                          const next = { ...current }
                          delete next[button.id]
                          return next
                        })
                        updateButton(button.id, (current) => {
                          if (current.action !== 'timeout') return current
                          const previousAuto = formatModerationDuration(current.durationSeconds)
                          const shouldUpdateLabel = !current.label || current.label === previousAuto
                          return {
                            ...current,
                            durationSeconds: preset.seconds,
                            ...(shouldUpdateLabel ? { label: preset.label } : {}),
                          }
                        })
                      }}
                    />
                  ))}
                </div>
              ) : null}

              {durationInvalid ? (
                <Text style={{ fontSize: 11, color: theme.dangerText }}>
                  {t('settings.moderation.error.invalidDuration', {
                    min: TWITCH_TIMEOUT.minSeconds,
                    max: TWITCH_TIMEOUT.maxSeconds,
                  })}
                </Text>
              ) : null}

              <div
                style={{
                  display: 'flex',
                  flexDirection: 'row',
                  alignItems: 'center',
                  flexWrap: 'wrap',
                  gap: 8,
                }}
              >
                <div
                  style={{
                    display: 'flex',
                    flexDirection: 'row',
                    alignItems: 'center',
                    gap: 6,
                    minWidth: 180,
                  }}
                >
                  <Text
                    style={{
                      fontSize: 11,
                      color: theme.text2,
                      flexShrink: 0,
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {`${t('settings.moderation.field.label')}:`}
                  </Text>
                  <CompactInput
                    testId={`mod-btn-label-${button.id}`}
                    value={button.label ?? ''}
                    width={165}
                    placeholder={t('settings.moderation.field.labelPlaceholder')}
                    onChange={(raw) => {
                      const nextLabel = raw.slice(0, MAX_MODERATION_BUTTON_LABEL_LENGTH)
                      updateButton(button.id, (current) => {
                        if (nextLabel.trim().length > 0) {
                          return { ...current, label: nextLabel }
                        }
                        const copy = { ...current }
                        delete copy.label
                        return copy
                      })
                    }}
                  />
                </div>

                {button.action === 'ban' ||
                button.action === 'timeout' ||
                button.action === 'warn' ? (
                  <div
                    style={{
                      display: 'flex',
                      flexDirection: 'row',
                      alignItems: 'center',
                      gap: 6,
                      flexGrow: 1,
                      minWidth: 180,
                    }}
                  >
                    <Text
                      style={{
                        fontSize: 11,
                        color: theme.text2,
                        flexShrink: 0,
                        whiteSpace: 'nowrap',
                      }}
                    >
                      {`${t('settings.moderation.field.reason')}:`}
                    </Text>
                    <CompactInput
                      testId={`mod-btn-reason-${button.id}`}
                      value={reasonValue}
                      flexGrow={1}
                      invalid={warnReasonInvalid}
                      placeholder={
                        button.action === 'warn'
                          ? t('settings.moderation.field.reasonRequiredPlaceholder')
                          : t('settings.moderation.field.reasonOptionalPlaceholder')
                      }
                      onChange={(raw) => {
                        const limited = raw.slice(0, MAX_MODERATION_BUTTON_REASON_LENGTH)
                        if (button.action === 'warn') {
                          if (limited.trim().length === 0) {
                            setWarnReasonDrafts((current) => ({ ...current, [button.id]: limited }))
                            return
                          }
                          setWarnReasonDrafts((current) => {
                            if (!(button.id in current)) return current
                            const next = { ...current }
                            delete next[button.id]
                            return next
                          })
                          updateButton(button.id, (current) =>
                            current.action === 'warn' ? { ...current, reason: limited } : current,
                          )
                          return
                        }
                        updateButton(button.id, (current) => {
                          if (current.action !== 'ban' && current.action !== 'timeout') {
                            return current
                          }
                          if (limited.trim().length > 0) {
                            return { ...current, reason: limited }
                          }
                          const copy = { ...current }
                          delete copy.reason
                          return copy
                        })
                      }}
                    />
                  </div>
                ) : null}
              </div>

              {warnReasonInvalid ? (
                <Text style={{ fontSize: 11, color: theme.dangerText }}>
                  {t('settings.moderation.error.reasonRequired')}
                </Text>
              ) : null}
            </div>
          )
        })}
      </div>

      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          justifyContent: 'space-between',
          flexWrap: 'wrap',
          gap: 8,
          paddingTop: 2,
        }}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            flexWrap: 'wrap',
            gap: 6,
          }}
        >
          <Text style={{ fontSize: 11, color: theme.text2, flexShrink: 0, whiteSpace: 'nowrap' }}>
            {`${t('settings.moderation.addLabel')}:`}
          </Text>
          <ActionButton
            testId="mod-btn-add-5m"
            disabled={!canAddMore}
            onClick={() =>
              addButton('timeout', { prefix: 'timeout-5m', durationSeconds: 300, label: '5m' })
            }
          >
            {t('settings.moderation.addTimeout5m')}
          </ActionButton>
          <ActionButton
            testId="mod-btn-add-10m"
            disabled={!canAddMore}
            onClick={() =>
              addButton('timeout', { prefix: 'timeout-10m', durationSeconds: 600, label: '10m' })
            }
          >
            {t('settings.moderation.addTimeout10m')}
          </ActionButton>
          <ActionButton
            testId="mod-btn-add-1h"
            disabled={!canAddMore}
            onClick={() =>
              addButton('timeout', { prefix: 'timeout-1h', durationSeconds: 3600, label: '1h' })
            }
          >
            {t('settings.moderation.addTimeout1h')}
          </ActionButton>
          <ActionButton
            testId="mod-btn-add-ban"
            disabled={!canAddMore}
            onClick={() => addButton('ban')}
          >
            {t('settings.moderation.addBan')}
          </ActionButton>
          <ActionButton
            testId="mod-btn-add-warn"
            disabled={!canAddMore}
            onClick={() => addButton('warn')}
          >
            {t('settings.moderation.addWarn')}
          </ActionButton>
          <ActionButton
            testId="mod-btn-add-delete"
            disabled={!canAddMore}
            onClick={() => addButton('delete_message', { prefix: 'delete' })}
          >
            {t('settings.moderation.addDelete')}
          </ActionButton>
          <ActionButton
            testId="mod-btn-add-unban"
            disabled={!canAddMore}
            onClick={() => addButton('unban')}
          >
            {t('settings.moderation.addUnban')}
          </ActionButton>
        </div>
        <ActionButton testId="mod-btn-reset" onClick={resetDefaults}>
          {t('settings.moderation.resetDefaults')}
        </ActionButton>
      </div>
    </div>
  )
}
