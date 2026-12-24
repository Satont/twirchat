import { useEffect, useMemo, useRef, useState } from 'react'

import { usePreviewVisibility } from '@/hooks/app/usePreviewVisibility'
import { withBase } from '@/lib/base-url'
import { DesktopIcon, DesktopThemeProvider, darkTheme } from '@/lib/gpuix-web'

import { DEFAULT_SCENE, DEFAULT_SOURCES, SCENE_ORDER, SCENES } from './consts'
import { SceneId, type ObsScene } from './types'

const DESKTOP_WAVE = [48, 62, 54, 71, 46, 65, 58, 76, 52, 60]
const MIC_WAVE = [64, 82, 52, 74, 88, 60, 44, 78, 68, 56]
const CPU_READINGS = ['1.0%', '1.1%', '0.9%', '1.2%', '1.0%']

function meterBarClass(level: number): string {
  if (level >= 82) return 'bg-[#ef4444]'
  if (level >= 65) return 'bg-[#eab308]'
  return 'bg-[#22c55e]'
}

export function ObsRemotePreview() {
  const rootRef = useRef<HTMLDivElement | null>(null)
  const isVisible = usePreviewVisibility(rootRef)

  const [activeSceneId, setActiveSceneId] = useState<SceneId>(SceneId.Lighthouse)
  const [isLive, setIsLive] = useState(true)
  const [isRecording, setIsRecording] = useState(false)
  const [panicMuted, setPanicMuted] = useState(false)
  const [sources, setSources] = useState(() => DEFAULT_SOURCES.map((source) => ({ ...source })))
  const [desktopLevel, setDesktopLevel] = useState(58)
  const [micLevel, setMicLevel] = useState(72)
  const [cpuUsage, setCpuUsage] = useState('1.0%')

  const desktopSlider = 72
  const micSlider = 80
  const userInteractedRef = useRef(false)
  const panicMutedRef = useRef(panicMuted)
  panicMutedRef.current = panicMuted

  const meterTickRef = useRef(0)
  const sceneCycleIdxRef = useRef(0)

  const activeScene = useMemo<ObsScene>(
    () => SCENES.find((s) => s.id === activeSceneId) ?? DEFAULT_SCENE,
    [activeSceneId],
  )

  const mixLevel = panicMuted ? 0 : Math.min(96, Math.round((desktopLevel + micLevel) / 2))

  function selectScene(id: SceneId): void {
    setActiveSceneId(id)
    userInteractedRef.current = true
  }

  function toggleSource(id: string): void {
    setSources((prev) =>
      prev.map((src) => (src.id === id ? { ...src, visible: !src.visible } : src)),
    )
    userInteractedRef.current = true
  }

  useEffect(() => {
    if (!isVisible) return

    const meterTimer = setInterval(() => {
      meterTickRef.current += 1
      const tick = meterTickRef.current
      if (panicMutedRef.current) {
        setDesktopLevel(0)
        setMicLevel(0)
      } else {
        setDesktopLevel(DESKTOP_WAVE[tick % DESKTOP_WAVE.length] ?? 55)
        setMicLevel(MIC_WAVE[(tick + 3) % MIC_WAVE.length] ?? 65)
      }
      if (tick % 5 === 0) {
        setCpuUsage(CPU_READINGS[(tick / 5) % CPU_READINGS.length] ?? '1.0%')
      }
    }, 240)

    const sceneTimer = setInterval(() => {
      if (userInteractedRef.current) return
      sceneCycleIdxRef.current = (sceneCycleIdxRef.current + 1) % SCENE_ORDER.length
      const next = SCENE_ORDER[sceneCycleIdxRef.current]
      if (next) setActiveSceneId(next)
    }, 4200)

    return () => {
      clearInterval(meterTimer)
      clearInterval(sceneTimer)
    }
  }, [isVisible])

  return (
    <DesktopThemeProvider theme={darkTheme}>
      <div
        ref={rootRef}
        className="flex h-full flex-col overflow-hidden rounded-2xl border shadow-[0_30px_90px_-24px_rgba(0,0,0,0.95),0_0_70px_-12px_rgba(139,92,246,0.32)] select-none [overflow-anchor:none]"
        style={{
          borderColor: darkTheme.border,
          backgroundColor: darkTheme.bg,
          color: darkTheme.text,
        }}
      >
        <div
          className="flex h-10 shrink-0 items-center gap-1 border-b px-2"
          style={{ borderColor: darkTheme.border, backgroundColor: darkTheme.navBg }}
        >
          <span className="inline-flex h-7 w-7 items-center justify-center rounded-md">
            <DesktopIcon name="chat" size={16} color={darkTheme.text2} />
          </span>
          <span className="relative inline-flex h-7 w-7 items-center justify-center rounded-md">
            <DesktopIcon name="globe" size={16} color={darkTheme.text2} />
            <span
              className="absolute -top-0.5 -right-0.5 inline-flex h-[13px] min-w-3 items-center justify-center rounded-[7px] border px-0.5 text-[9px] leading-[11px] font-bold"
              style={{
                borderColor: darkTheme.navBg,
                backgroundColor: darkTheme.surface2,
                color: darkTheme.successText,
              }}
            >
              4
            </span>
          </span>
          <span className="inline-flex h-7 w-7 items-center justify-center rounded-md">
            <DesktopIcon name="settings" size={16} color={darkTheme.text2} />
          </span>
          <span
            className="inline-flex h-7 w-7 items-center justify-center rounded-md"
            style={{ backgroundColor: darkTheme.accent.tint15 }}
          >
            <DesktopIcon name="monitor" size={16} color={darkTheme.accent.primary} />
          </span>
        </div>

        <div
          className="flex shrink-0 flex-col gap-2 border-b px-3.5 py-3"
          style={{ borderColor: darkTheme.border }}
        >
          <div className="flex items-start justify-between gap-2">
            <div>
              <div className="text-[15px] font-bold text-[#ecebf1]">OBS Remote</div>
              <div className="mt-0.5 text-[10.5px] font-medium text-[#4ade80]">
                Connected · OBS 33.0.0 · Streaming PC
              </div>
            </div>
            <span className="rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2.5 py-1 text-[10.5px] font-medium text-[#ecebf1]">
              Add connection
            </span>
          </div>

          <div className="flex flex-wrap items-center gap-1.5 text-[10.5px]">
            <span className="rounded-md bg-[#a78bfa] px-2.5 py-1 font-semibold text-[#17161c]">
              Streaming PC
            </span>
            <span className="rounded-md bg-[#a78bfa] px-2.5 py-1 font-semibold text-[#17161c]">
              Disconnect
            </span>
            <span className="rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2.5 py-1 text-[#ecebf1]">
              Edit
            </span>
            <span className="rounded-md border border-[#ef4444]/35 bg-[#ef4444]/10 px-2.5 py-1 text-[#fca5a5]">
              Remove
            </span>
          </div>
        </div>

        <div className="flex flex-1 flex-col justify-between gap-2.5 p-3.5">
          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 text-[11px] font-semibold transition ${
                isLive
                  ? 'bg-[#a78bfa] text-[#17161c]'
                  : 'border border-[#2f2d39] bg-[#1f1e26] text-[#ecebf1]'
              }`}
              onClick={() => setIsLive((prev) => !prev)}
            >
              {isLive ? (
                <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#ef4444]" />
              ) : null}
              <span>{isLive ? 'Go live' : 'Stop live'}</span>
            </button>

            <button
              type="button"
              className={`cursor-pointer rounded-md border px-2.5 py-1 text-[11px] font-medium transition ${
                isRecording
                  ? 'border-[#ef4444]/50 bg-[#ef4444]/20 text-[#fca5a5]'
                  : 'border-[#2f2d39] bg-[#1f1e26] text-[#ecebf1] hover:border-[#4b485c]'
              }`}
              onClick={() => setIsRecording((prev) => !prev)}
            >
              {isRecording ? 'Rec ●' : 'Record'}
            </button>

            <span className="rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2 py-1 text-[10.5px] text-[#9896a8]">
              Pause
            </span>
            <span className="rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2 py-1 text-[10.5px] text-[#ecebf1]">
              Virtual camera
            </span>
            <span className="rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2 py-1 text-[10.5px] text-[#ecebf1]">
              Replay buffer
            </span>
            <span className="hidden rounded-md border border-[#2f2d39] bg-[#1f1e26] px-2 py-1 text-[10.5px] text-[#ecebf1] sm:inline-block">
              Studio mode
            </span>
          </div>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-12">
            <div className="flex flex-col sm:col-span-7">
              <div className="mb-1.5 flex items-center justify-between text-[10px]">
                <span className="font-semibold tracking-wide text-[#f87171]">
                  PROGRAM · {activeScene.name}
                </span>
                <span className="font-mono text-[#8d8a9c]">1080p60</span>
              </div>

              <div className="relative aspect-[16/10] w-full overflow-hidden rounded-xl border border-[#2f2d39] bg-[#0b1017]">
                <img
                  key={activeScene.id}
                  src={withBase(`images/obs/${activeScene.image}`)}
                  alt={activeScene.name}
                  className="h-full w-full object-cover transition-opacity duration-200"
                  draggable={false}
                />
              </div>

              <div className="mt-1.5 font-mono text-[10px] text-[#8d8a9c]">
                60.0 FPS · CPU {cpuUsage} · 0 skipped frames · 1.0 GB free
              </div>
            </div>

            <div className="flex flex-col justify-between gap-2.5 sm:col-span-5">
              <div>
                <div className="mb-1.5 flex items-center justify-between">
                  <span className="text-[11px] font-semibold text-white">Scenes</span>
                  <span className="text-[10px] text-[#8d8a9c]">Click to switch</span>
                </div>
                <div className="flex flex-col gap-1.5">
                  {SCENES.map((scene) => (
                    <button
                      key={scene.id}
                      type="button"
                      className={`w-full cursor-pointer rounded-md border px-2.5 py-1.5 text-left text-[11px] font-medium transition ${
                        activeSceneId === scene.id
                          ? 'border-[#a78bfa] bg-[#a78bfa] font-semibold text-[#17161c]'
                          : 'border-[#34323f] bg-[#211f2a] text-[#d4d2df] hover:border-[#4b485c]'
                      }`}
                      onClick={() => selectScene(scene.id)}
                    >
                      {activeSceneId === scene.id ? `PROGRAM · ${scene.name}` : scene.name}
                    </button>
                  ))}
                </div>
              </div>

              <div>
                <div className="mb-1.5 flex items-center justify-between">
                  <span className="text-[11px] font-semibold text-white">Sources</span>
                  <span className="font-mono text-[10px] text-[#8d8a9c]">{sources.length}</span>
                </div>
                <div className="flex flex-col gap-1">
                  {sources.map((src) => (
                    <button
                      key={src.id}
                      type="button"
                      className={`w-full cursor-pointer rounded-md border px-2.5 py-1 text-left text-[10.5px] font-medium transition ${
                        src.visible
                          ? 'border-[#a78bfa] bg-[#a78bfa] font-semibold text-[#17161c]'
                          : 'border-[#2f2d39] bg-[#1f1e26] text-[#9896a8] hover:border-[#464357]'
                      }`}
                      onClick={() => toggleSource(src.id)}
                    >
                      {src.visible ? `● ${src.name}` : `○ ${src.name}`}
                    </button>
                  ))}
                </div>
              </div>
            </div>
          </div>

          <div className="border-t border-[#2b2935] pt-2.5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2.5">
                <span className="text-xs font-semibold text-white">Audio mixer</span>
                <div className="hidden h-1.5 w-24 overflow-hidden rounded-full bg-[#262432] sm:block">
                  <div
                    className="h-full rounded-full bg-gradient-to-r from-[#34d399] via-[#fbbf24] to-[#f87171] transition-all duration-200"
                    style={{ width: `${mixLevel}%` }}
                  />
                </div>
              </div>

              <button
                type="button"
                className={`cursor-pointer rounded-md border px-2.5 py-1 text-[10px] font-semibold transition ${
                  panicMuted
                    ? 'border-[#ef4444] bg-[#ef4444] text-white'
                    : 'border-[#f87171]/35 bg-[#2a1c20] text-[#fca5a5] hover:bg-[#3a2328]'
                }`}
                onClick={() => setPanicMuted((prev) => !prev)}
              >
                {panicMuted ? 'Muted (click to unmute)' : 'Panic mute'}
              </button>
            </div>

            <div className="mt-2 grid grid-cols-2 gap-2.5">
              <div className="rounded-[7px] bg-[#1f1e26] p-2.5">
                <div className="text-[11.5px] font-semibold text-[#ecebf1]">Desktop Audio</div>
                <div className="text-[9.5px] text-[#9896a8]">Global · Output</div>
                <div className="mt-1.5 space-y-[3px]">
                  <div className="h-[7px] w-full overflow-hidden rounded-sm bg-[#2f2d39]">
                    <div
                      className={`h-full transition-all duration-200 ${meterBarClass(desktopLevel)}`}
                      style={{ width: `${desktopLevel}%` }}
                    />
                  </div>
                  <div className="h-[7px] w-full overflow-hidden rounded-sm bg-[#2f2d39]">
                    <div
                      className={`h-full transition-all duration-200 ${meterBarClass(desktopLevel - 6)}`}
                      style={{ width: `${Math.max(0, desktopLevel - 6)}%` }}
                    />
                  </div>
                </div>
                <div className="mt-2 flex items-center gap-1.5 text-[10px]">
                  <span className="w-16 rounded border border-[#2f2d39] bg-[#17161c] px-1.5 py-0.5 font-mono text-[#ecebf1]">
                    {panicMuted ? 'MUTED' : '-12.0'}
                  </span>
                  <span className="text-[#9896a8]">dB</span>
                  <span className="rounded border border-[#2f2d39] bg-[#262530] px-1.5 py-0.5 text-[#9896a8]">
                    Set
                  </span>
                </div>
                <div className="relative mt-2 h-1.5 w-full rounded-full bg-[#2f2d39]">
                  <div
                    className="h-full rounded-full bg-[#a78bfa]"
                    style={{ width: `${panicMuted ? 0 : desktopSlider}%` }}
                  />
                  <span
                    className="absolute top-1/2 h-3 w-3 -translate-x-1/2 -translate-y-1/2 rounded-full bg-white shadow"
                    style={{ left: `${panicMuted ? 0 : desktopSlider}%` }}
                  />
                </div>
              </div>

              <div className="rounded-[7px] bg-[#1f1e26] p-2.5">
                <div className="text-[11.5px] font-semibold text-[#ecebf1]">Microphone</div>
                <div className="text-[9.5px] text-[#9896a8]">Active · Output</div>
                <div className="mt-1.5 space-y-[3px]">
                  <div className="h-[7px] w-full overflow-hidden rounded-sm bg-[#2f2d39]">
                    <div
                      className={`h-full transition-all duration-200 ${meterBarClass(micLevel)}`}
                      style={{ width: `${micLevel}%` }}
                    />
                  </div>
                  <div className="h-[7px] w-full overflow-hidden rounded-sm bg-[#2f2d39]">
                    <div
                      className={`h-full transition-all duration-200 ${meterBarClass(micLevel - 5)}`}
                      style={{ width: `${Math.max(0, micLevel - 5)}%` }}
                    />
                  </div>
                </div>
                <div className="mt-2 flex items-center gap-1.5 text-[10px]">
                  <span className="w-16 rounded border border-[#2f2d39] bg-[#17161c] px-1.5 py-0.5 font-mono text-[#ecebf1]">
                    {panicMuted ? 'MUTED' : '-6.5'}
                  </span>
                  <span className="text-[#9896a8]">dB</span>
                  <span className="rounded border border-[#2f2d39] bg-[#262530] px-1.5 py-0.5 text-[#9896a8]">
                    Set
                  </span>
                </div>
                <div className="relative mt-2 h-1.5 w-full rounded-full bg-[#2f2d39]">
                  <div
                    className="h-full rounded-full bg-[#a78bfa]"
                    style={{ width: `${panicMuted ? 0 : micSlider}%` }}
                  />
                  <span
                    className="absolute top-1/2 h-3 w-3 -translate-x-1/2 -translate-y-1/2 rounded-full bg-white shadow"
                    style={{ left: `${panicMuted ? 0 : micSlider}%` }}
                  />
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </DesktopThemeProvider>
  )
}
