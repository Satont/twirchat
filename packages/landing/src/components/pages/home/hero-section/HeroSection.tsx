import { ArrowUpRight, Download, Loader2 } from 'lucide-react'
import { Fragment, useEffect, useState } from 'react'

import { HeroChatPreview } from '@/components/app/hero-chat-preview/HeroChatPreview'
import { TwirLogo } from '@/components/brand/TwirLogo'
import { PlatformStrip } from '@/components/features/PlatformStrip'
import {
  DEFAULT_DOWNLOAD_HREF,
  DEFAULT_DOWNLOAD_LABEL,
  HERO_DOWNLOAD_HREF,
  HERO_DOWNLOAD_LABEL,
  OS_OPTIONS,
} from '@/components/pages/home/consts'
import { DownloadOsIcon } from '@/components/pages/home/download-section/DownloadOsIcon'
import { detectClientOs } from '@/components/pages/home/utils'
import { Button } from '@/components/ui/buttons/Button'
import { Divider } from '@/components/ui/dividers/Divider'
import type { OsId } from '@/data/landing'
import { useDownloadCooldown } from '@/hooks/app/useDownloadCooldown'

export function HeroSection() {
  const [selectedOs, setSelectedOs] = useState<OsId | null>(null)
  const { isCoolingDown, handleDownloadClick } = useDownloadCooldown()

  useEffect(() => {
    setSelectedOs(detectClientOs())
  }, [])

  const downloadHref = selectedOs ? HERO_DOWNLOAD_HREF[selectedOs] : DEFAULT_DOWNLOAD_HREF
  const downloadLabel = selectedOs ? HERO_DOWNLOAD_LABEL[selectedOs] : DEFAULT_DOWNLOAD_LABEL

  return (
    <section className="twir-hero-glow relative overflow-hidden border-b border-white/8">
      <div className="mx-auto max-w-7xl px-4 py-16 sm:px-6 lg:px-8 lg:py-24">
        <div className="grid grid-cols-1 items-center gap-12 lg:grid-cols-12 lg:gap-10">
          <div className="flex flex-col items-center text-center lg:col-span-7 lg:items-start lg:text-left">
            <h1 className="mx-auto mt-6 max-w-2xl text-[72px] leading-[0.92] font-bold tracking-[0.04em] text-white min-[400px]:text-[96px] sm:text-[120px] lg:mx-0">
              <span className="flex items-center gap-[0.2em]">
                <span className="hero-title-word [text-shadow:0_2px_0_rgba(0,0,0,0.85),0_10px_30px_rgba(0,0,0,0.6)]">
                  Twir
                </span>
                <span className="hero-title-word hero-title-icon relative mb-10 inline-flex items-center justify-center">
                  <span className="hero-wave hero-wave-far" />
                  <span className="hero-wave hero-wave-outer" />
                  <span className="hero-wave hero-wave-middle" />
                  <span className="hero-wave hero-wave-inner" />
                  <TwirLogo sizeClass="relative h-[0.82em] w-[0.82em]" />
                </span>
              </span>
              <span className="hero-title-word hero-title-chat block bg-linear-to-b from-white to-black bg-clip-text pl-[0.9em] text-transparent min-[400px]:pl-[1.4em] sm:pl-[1.8em]">
                Chat
              </span>
            </h1>

            <div className="mt-5 flex w-fit max-w-full flex-col gap-7 lg:mx-0">
              <p className="hero-description reveal-item reveal-d3 hero-line hero-line-1 w-full text-lg leading-relaxed font-medium text-zinc-400 sm:text-xl lg:pl-4">
                A chat client designed for conversations on streams across popular platforms.
              </p>

              <div className="flex w-full flex-col gap-2">
                <div className="reveal-item reveal-d4">
                  <PlatformStrip />
                </div>

                <div className="flex w-full flex-col items-center gap-2.5 lg:items-start">
                  <Button
                    href={downloadHref}
                    disabled={isCoolingDown('hero')}
                    variant="primary"
                    size="lg"
                    className="reveal-item reveal-d5 w-full"
                    onClick={(event) => handleDownloadClick(event, 'hero', downloadHref)}
                  >
                    {isCoolingDown('hero') ? (
                      <Loader2 className="h-4 w-4 animate-spin" />
                    ) : (
                      <Download className="h-4 w-4" />
                    )}
                    <span>{isCoolingDown('hero') ? 'Downloading...' : downloadLabel}</span>
                  </Button>

                  <div className="reveal-item reveal-d6 flex w-full items-center justify-between gap-3">
                    <div className="inline-flex items-center gap-2 rounded-lg border border-white/10 bg-white/5 p-1 shadow-[0_8px_24px_-10px_rgba(93,88,245,0.45)]">
                      {OS_OPTIONS.map((option, index) => (
                        <Fragment key={option.id}>
                          {index > 0 ? <Divider /> : null}
                          <button
                            type="button"
                            className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition ${
                              selectedOs === option.id
                                ? 'bg-brand/25 text-white ring-1 ring-brand/60'
                                : 'text-ink-muted hover:bg-white/6 hover:text-white'
                            }`}
                            onClick={() => setSelectedOs(option.id)}
                          >
                            <DownloadOsIcon os={option.id} />
                            <span>{option.label}</span>
                          </button>
                        </Fragment>
                      ))}
                    </div>

                    <a
                      href="#download"
                      className="flex items-center justify-center gap-1 pr-0.5 text-xs font-medium text-ink-muted underline decoration-ink-muted/60 underline-offset-4 transition hover:text-white hover:decoration-white"
                    >
                      <span>All downloads</span>
                      <ArrowUpRight className="h-3.5 w-3.5" />
                    </a>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <div className="reveal-item reveal-d4 lg:col-span-5">
            <HeroChatPreview />
          </div>
        </div>
      </div>
    </section>
  )
}
