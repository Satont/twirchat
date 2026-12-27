import { Download, Loader2 } from 'lucide-react'
import { useState } from 'react'

import { Button } from '@/components/ui/buttons/Button'
import { Card } from '@/components/ui/cards/Card'
import { SectionHeader } from '@/components/ui/section-headers/SectionHeader'
import {
  DOWNLOAD_TARGETS,
  type DownloadPackageOption,
  type DownloadTarget,
  type LinuxPackageId,
} from '@/data/landing'
import { useDownloadCooldown } from '@/hooks/app/useDownloadCooldown'

import { ArchAurBanner } from './ArchAurBanner'
import { DownloadOsIcon } from './DownloadOsIcon'

export function DownloadSection() {
  const [selectedLinuxPkg, setSelectedLinuxPkg] = useState<LinuxPackageId>('appimage')
  const { isCoolingDown, handleDownloadClick } = useDownloadCooldown()

  function activePackageOption(target: DownloadTarget): DownloadPackageOption | undefined {
    return target.packageOptions?.find((opt) => opt.id === selectedLinuxPkg)
  }

  return (
    <section
      id="download"
      className="relative overflow-hidden border-t border-white/8 bg-black/20 py-20 lg:py-28"
    >
      <div className="pointer-events-none absolute top-8 right-8 h-16 w-16 lg:top-10 lg:right-14">
        <span className="section-wave section-wave-4" />
        <span className="section-wave section-wave-3" />
        <span className="section-wave section-wave-2" />
        <span className="section-wave section-wave-1" />
      </div>
      <div className="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
        <SectionHeader
          title="Installation & Updates"
          description="Download TwirChat for your desktop. Free builds for Linux, Windows, and macOS with automatic in-app updates applied cleanly on restart."
          align="center"
        />

        <div className="mt-12 grid grid-cols-1 gap-5 lg:grid-cols-3">
          {DOWNLOAD_TARGETS.map((target, idx) => {
            const option = activePackageOption(target)
            const href = option?.href ?? target.href
            const cooling = isCoolingDown(target.id)

            return (
              <Card
                key={target.id}
                className={`reveal-item flex flex-col justify-between reveal-d${idx + 3}`}
              >
                <div>
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex min-w-0 items-center gap-3">
                      <span className="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-white/10 bg-surface-elevated text-ink-secondary">
                        <DownloadOsIcon os={target.id} />
                      </span>
                      <div className="min-w-0">
                        <h3 className="text-base font-semibold text-white">{target.os}</h3>
                        <p className="truncate text-xs text-ink-muted">
                          {option?.packageName ?? target.packageName}
                        </p>
                      </div>
                    </div>

                    {target.packageOptions ? (
                      <div
                        className="inline-flex shrink-0 items-center rounded-lg border border-white/8 bg-surface-elevated p-0.5"
                        role="group"
                        aria-label={target.packageOptionsLabel ?? 'Package format'}
                      >
                        {target.packageOptions.map((opt) => (
                          <button
                            key={opt.id}
                            type="button"
                            aria-pressed={selectedLinuxPkg === opt.id}
                            className={`cursor-pointer rounded-md px-2 py-1 text-[11px] font-medium transition-colors ${
                              selectedLinuxPkg === opt.id
                                ? 'bg-white/12 text-white'
                                : 'text-ink-muted hover:text-white'
                            }`}
                            onClick={() => setSelectedLinuxPkg(opt.id)}
                          >
                            {opt.label}
                          </button>
                        ))}
                      </div>
                    ) : null}
                  </div>

                  <ul className="mt-5 space-y-2 border-t border-white/7 pt-4 text-xs text-ink-muted">
                    {target.requirements.map((req) => (
                      <li key={req} className="flex items-center gap-2">
                        <span className="h-1 w-1 shrink-0 rounded-full bg-ink-subtle" />
                        <span>{req}</span>
                      </li>
                    ))}
                  </ul>
                </div>

                <div className="mt-6">
                  <Button
                    href={href}
                    disabled={cooling}
                    variant="primary"
                    className="w-full"
                    onClick={(event) => handleDownloadClick(event, target.id, href)}
                  >
                    {cooling ? (
                      <Loader2 className="h-4 w-4 shrink-0 animate-spin" />
                    ) : (
                      <Download className="h-4 w-4 shrink-0" />
                    )}
                    <span>
                      {cooling ? 'Downloading...' : (option?.ctaLabel ?? target.ctaLabel)}
                    </span>
                  </Button>
                </div>
              </Card>
            )
          })}
        </div>

        <ArchAurBanner />
      </div>
    </section>
  )
}
