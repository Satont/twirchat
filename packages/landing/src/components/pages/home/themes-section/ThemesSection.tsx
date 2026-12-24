import { useState } from 'react'

import { ThemeLivePreview } from '@/components/app/theme-live-preview/ThemeLivePreview'
import { SectionHeader } from '@/components/ui/section-headers/SectionHeader'
import { THEME_PRESETS } from '@/data/landing'

export function ThemesSection() {
  const [selectedThemeId, setSelectedThemeId] = useState<string>(
    THEME_PRESETS[0]?.id ?? 'default-dark',
  )
  const activeThemePreset =
    THEME_PRESETS.find((preset) => preset.id === selectedThemeId) ?? THEME_PRESETS[0]

  return (
    <section id="themes" className="relative overflow-hidden bg-surface/30 py-20 lg:py-28">
      <div className="pointer-events-none absolute top-8 right-10 h-16 w-16 lg:top-10 lg:right-16">
        <span className="section-wave section-wave-4" />
        <span className="section-wave section-wave-3" />
        <span className="section-wave section-wave-2" />
        <span className="section-wave section-wave-1" />
      </div>
      <div className="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
        <SectionHeader
          title="Themes"
          description="The app offers over 40 themes to choose from, including popular options such as Default Dark, Dusk, Catppuccin, Everforest, Gruvbox, and Daybreak. You can also create your own custom themes to match your personal preferences."
        />

        <div className="mt-10 grid grid-cols-1 items-stretch gap-6 lg:grid-cols-12">
          <div className="reveal-item reveal-d3 min-w-0 lg:col-span-8">
            <div className="aspect-[16/10] overflow-hidden rounded-2xl border border-white/10 bg-[#0D0D12] p-2">
              {activeThemePreset ? <ThemeLivePreview preset={activeThemePreset} /> : null}
            </div>
          </div>

          <div className="grid min-w-0 grid-rows-6 gap-2.5 lg:col-span-4">
            {THEME_PRESETS.map((preset, idx) => (
              <button
                key={preset.id}
                type="button"
                className={`reveal-item flex h-full w-full min-w-0 cursor-pointer items-center rounded-2xl border px-4 py-3 text-left transition-colors duration-150 reveal-d${Math.min(idx + 1, 6)} ${
                  selectedThemeId === preset.id
                    ? 'border-brand bg-surface-elevated shadow-[0_0_0_1px_rgba(93,88,245,0.35)]'
                    : 'border-white/8 bg-surface hover:border-white/18 hover:bg-surface-elevated/70'
                }`}
                onClick={() => setSelectedThemeId(preset.id)}
              >
                <div className="flex w-full min-w-0 items-center justify-between gap-3">
                  <div className="min-w-0">
                    <div className="text-sm font-semibold text-white">{preset.name}</div>
                    <div className="truncate text-xs text-ink-muted">{preset.subtitle}</div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    {Object.entries(preset.colors).map(([key, hex]) => (
                      <span
                        key={key}
                        className="h-5 w-5 rounded-full border border-white/15"
                        style={{ backgroundColor: hex }}
                        title={`${key}: ${hex}`}
                      />
                    ))}
                  </div>
                </div>
              </button>
            ))}
          </div>
        </div>
      </div>
    </section>
  )
}
