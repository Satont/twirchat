import { motion } from '@gpuix/react'
import { useState } from 'react'

import type { ObsAudioInput, ObsRemoteCommand } from '../../../services/obs-remote'
import { useT } from '../../hooks/use-translation'
import { useStoreSelector } from '../../state/use-store'
import { useTheme } from '../../theme/context'
import { ActionButton, FormInput } from '../ui/Forms/Form'
import { Text } from '../ui/Texts/Text'
import { Section } from './Controls'
import { Fader } from './Fader'
import {
  IDLE_METER_READING,
  METER_GREEN_RATIO,
  METER_YELLOW_RATIO,
  meterRatioToWidth,
  meterTransitionForDirection,
  type MeterReading,
  type ObsMeterStore,
} from './meter-store'

const CHANNEL_WIDTH = 270
const CHANNEL_PADDING = 10
const CHANNEL_METER_WIDTH = CHANNEL_WIDTH - 2 * CHANNEL_PADDING
const MIX_METER_WIDTH = 180
const METER_CHANNELS: readonly [0, 1] = [0, 1]

interface MixerProps {
  inputs: ObsAudioInput[]
  meters: ObsMeterStore
  panicActive: boolean
  run: (command: ObsRemoteCommand) => void
  disabled: boolean
}

function Meter({ reading, width }: { reading: MeterReading; width: number }) {
  const theme = useTheme()
  const greenWidth = Math.round(width * METER_GREEN_RATIO)
  const yellowWidth = Math.round(width * METER_YELLOW_RATIO)
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 3, width }}>
      {METER_CHANNELS.map((channel) => (
        <div
          key={channel}
          style={{
            height: 7,
            width,
            backgroundColor: theme.border,
            borderRadius: 2,
            overflow: 'hidden',
          }}
        >
          <motion.div
            initial={false}
            animate={{ width: meterRatioToWidth(reading.ratios[channel], width) }}
            transition={meterTransitionForDirection(reading.directions[channel])}
            style={{
              height: 7,
              overflow: 'hidden',
            }}
          >
            <div
              style={{
                display: 'flex',
                flexDirection: 'row',
                width,
                height: 7,
              }}
            >
              <div
                style={{
                  width: greenWidth,
                  height: 7,
                  backgroundColor: '#22c55e',
                  flexShrink: 0,
                }}
              />
              <div
                style={{
                  width: yellowWidth,
                  height: 7,
                  backgroundColor: '#eab308',
                  flexShrink: 0,
                }}
              />
              <div
                style={{
                  flexGrow: 1,
                  height: 7,
                  backgroundColor: '#ef4444',
                }}
              />
            </div>
          </motion.div>
        </div>
      ))}
    </div>
  )
}

function ChannelMeter({
  meters,
  name,
  width,
}: {
  meters: ObsMeterStore
  name: string
  width: number
}) {
  const reading = useStoreSelector(
    meters.store,
    (state) => state.channels.get(name) ?? IDLE_METER_READING,
  )
  return <Meter reading={reading} width={width} />
}

function EstimatedMixMeter({ meters, width }: { meters: ObsMeterStore; width: number }) {
  const reading = useStoreSelector(meters.store, (state) => state.mix)
  return <Meter reading={reading} width={width} />
}

function Channel({
  input,
  meters,
  run,
  hide,
  disabled,
}: {
  input: ObsAudioInput
  meters: ObsMeterStore
  run: MixerProps['run']
  hide: () => void
  disabled: boolean
}) {
  const theme = useTheme()
  const { t } = useT()
  const [draft, setDraft] = useState<string | null>(null)
  const db = Number(draft)
  return (
    <div
      style={{
        width: CHANNEL_WIDTH,
        flexShrink: 0,
        backgroundColor: theme.surface2,
        borderRadius: 7,
        padding: CHANNEL_PADDING,
        display: 'flex',
        flexDirection: 'column',
        gap: 6,
      }}
    >
      <Text style={{ fontSize: 12, fontWeight: 600, color: theme.text }}>{input.name}</Text>
      <Text style={{ fontSize: 10, color: theme.text2 }}>
        {`${input.global ? t('obsRemote.mixer.global') : input.active ? t('obsRemote.mixer.active') : t('obsRemote.mixer.inactive')} · ${input.monitoring === 'OBS_MONITORING_TYPE_MONITOR_ONLY' ? t('obsRemote.mixer.monitorOnly') : input.monitoring === 'OBS_MONITORING_TYPE_MONITOR_AND_OUTPUT' ? t('obsRemote.mixer.monitorAndOutput') : t('obsRemote.mixer.output')}`}
      </Text>
      <ChannelMeter meters={meters} name={input.name} width={CHANNEL_METER_WIDTH} />
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 5 }}>
        <div style={{ width: 86, flexShrink: 0 }}>
          <FormInput
            testId={`obs-volume-${input.name}`}
            value={draft ?? input.volumeDb.toFixed(1)}
            onChange={setDraft}
          />
        </div>
        <Text style={{ color: theme.text2, fontSize: 11 }}>dB</Text>
        <ActionButton
          disabled={
            disabled ||
            draft === null ||
            draft.trim() === '' ||
            !Number.isFinite(db) ||
            db < -100 ||
            db > 26
          }
          onClick={() => {
            run({ kind: 'volume', input: input.name, db })
            setDraft(null)
          }}
        >
          {t('obsRemote.mixer.set')}
        </ActionButton>
      </div>
      <Fader
        name={input.name}
        value={input.volumeDb}
        width={CHANNEL_WIDTH - 2 * CHANNEL_PADDING}
        disabled={disabled}
        onCommit={(next) => run({ kind: 'volume', input: input.name, db: next })}
      />
      <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: 4 }}>
        <ActionButton
          testId={`obs-mute-${input.name}`}
          disabled={disabled}
          danger={input.muted}
          onClick={() => run({ kind: 'mute', input: input.name, muted: !input.muted })}
        >
          {input.muted ? t('obsRemote.mixer.unmute') : t('obsRemote.mixer.mute')}
        </ActionButton>
        <ActionButton
          disabled={disabled}
          primary={input.monitoring === 'OBS_MONITORING_TYPE_MONITOR_AND_OUTPUT'}
          onClick={() =>
            run({
              kind: 'monitoring',
              input: input.name,
              mode:
                input.monitoring === 'OBS_MONITORING_TYPE_MONITOR_AND_OUTPUT'
                  ? 'OBS_MONITORING_TYPE_NONE'
                  : 'OBS_MONITORING_TYPE_MONITOR_AND_OUTPUT',
            })
          }
        >
          {t('obsRemote.mixer.monitor')}
        </ActionButton>
        <ActionButton
          testId={`obs-reset-volume-${input.name}`}
          disabled={disabled}
          onClick={() => {
            setDraft(null)
            run({ kind: 'volume', input: input.name, db: 0 })
          }}
        >
          0 dB
        </ActionButton>
        <ActionButton testId={`obs-hide-${input.name}`} onClick={hide}>
          {t('obsRemote.mixer.hide')}
        </ActionButton>
      </div>
    </div>
  )
}

export function Mixer({ inputs, meters, panicActive, run, disabled }: MixerProps) {
  const theme = useTheme()
  const { t } = useT()
  const [hidden, setHidden] = useState<string[]>([])
  return (
    <Section
      title={t('obsRemote.mixer.title')}
      action={
        <div style={{ display: 'flex', flexDirection: 'row', gap: 6 }}>
          {hidden.length ? (
            <ActionButton testId="obs-restore-channels" onClick={() => setHidden([])}>
              {t('obsRemote.mixer.restoreHidden', { count: hidden.length })}
            </ActionButton>
          ) : null}
          <ActionButton
            testId="obs-panic"
            disabled={disabled}
            danger
            onClick={() => run({ kind: panicActive ? 'undo-panic' : 'panic' })}
          >
            {panicActive ? t('obsRemote.mixer.undoPanic') : t('obsRemote.mixer.panic')}
          </ActionButton>
        </div>
      }
    >
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 12 }}>
        <Text style={{ color: theme.text2, fontSize: 11 }}>{t('obsRemote.mixer.estimated')}</Text>
        <EstimatedMixMeter meters={meters} width={MIX_METER_WIDTH} />
        <Text style={{ color: theme.text2, fontSize: 10 }}>{t('obsRemote.mixer.scale')}</Text>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}>
        {inputs
          .filter((input) => !hidden.includes(input.name))
          .map((input) => (
            <Channel
              key={input.name}
              input={input}
              meters={meters}
              disabled={disabled}
              run={run}
              hide={() =>
                setHidden((current) => [
                  ...current.filter((name) => inputs.some((item) => item.name === name)),
                  input.name,
                ])
              }
            />
          ))}
        {!inputs.length ? (
          <Text style={{ color: theme.text2, fontSize: 12 }}>{t('obsRemote.mixer.empty')}</Text>
        ) : null}
      </div>
    </Section>
  )
}
