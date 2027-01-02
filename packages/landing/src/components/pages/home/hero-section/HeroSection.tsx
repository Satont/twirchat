import { ArrowUpRight, Download, Loader2 } from 'lucide-react'
import { useEffect, useState } from 'react'

import { HeroChatPreview } from '@/components/app/hero-chat-preview/HeroChatPreview'
import { TwirLogo } from '@/components/brand/TwirLogo'
import { PlatformStrip } from '@/components/features/PlatformStrip'
import {
  DEFAULT_DOWNLOAD_HREF,
  DEFAULT_DOWNLOAD_LABEL,
  HERO_DOWNLOAD_HREF,
  HERO_DOWNLOAD_LABEL,
} from '@/components/pages/home/consts'
import { detectClientOs } from '@/components/pages/home/utils'
import { Button } from '@/components/ui/buttons/Button'
import type { OsId } from '@/data/landing'
import { useDownloadCooldown } from '@/hooks/app/useDownloadCooldown'

import { OsSwitcher } from './OsSwitcher'

export function HeroSection() {
  const [selectedOs, setSelectedOs] = useState<OsId | null>('linux')
  const { isCoolingDown, handleDownloadClick } = useDownloadCooldown()

  useEffect(() => {
    setSelectedOs(detectClientOs())
  }, [])

  const downloadHref = selectedOs ? HERO_DOWNLOAD_HREF[selectedOs] : DEFAULT_DOWNLOAD_HREF
  const downloadLabel = selectedOs ? HERO_DOWNLOAD_LABEL[selectedOs] : DEFAULT_DOWNLOAD_LABEL

  return (
    <section className="twir-hero-glow relative overflow-hidden border-b border-white/8">
      <div className="mx-auto max-w-7xl px-4 py-16 sm:px-6 lg:px-8 lg:py-24">
        <div className="flex flex-col items-center gap-12 lg:flex-row lg:items-start lg:justify-between lg:gap-16 xl:gap-24">
          <div className="flex w-full flex-col items-center text-center lg:max-w-[620px] lg:items-start lg:text-left">
            <div
              aria-hidden="true"
              className="mx-auto mt-4 max-w-2xl text-[72px] leading-[0.92] font-bold tracking-[0.04em] text-white min-[400px]:text-[96px] sm:text-[120px] lg:mx-0"
            >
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
              <span className="hero-title-word hero-title-chat block bg-linear-to-b from-white via-zinc-200 to-zinc-400 bg-clip-text pl-[0.9em] text-transparent min-[400px]:pl-[1.4em] sm:pl-[1.8em]">
                Chat
              </span>
            </div>

            <div className="mt-5 flex w-fit max-w-[88%] flex-col gap-5 lg:mx-0">
              <h1 className="text-xl font-semibold tracking-tight text-white sm:text-2xl lg:pl-4">
                TwirChat — Native Desktop Live Chat Client
              </h1>

              <p className="hero-description hero-line hero-line-1 w-full text-base leading-relaxed font-medium text-zinc-300 sm:text-lg lg:pl-4">
                TwirChat is a free, open-source native desktop application for streamers,
                moderators, and viewers to read, send, and moderate live text chats across Twitch,
                YouTube, Kick, and VK Video Live. Download freely with no account required on this
                website. TwirChat does not generate, edit, or analyze images or video.
              </p>

              <div className="flex w-full flex-col gap-2">
                <div>
                  <PlatformStrip />
                </div>

                <div className="flex w-full flex-col items-center gap-2.5 lg:items-start">
                  <Button
                    href={downloadHref}
                    disabled={isCoolingDown('hero')}
                    variant="primary"
                    size="lg"
                    className="w-full"
                    onClick={(event) => handleDownloadClick(event, 'hero', downloadHref)}
                  >
                    {isCoolingDown('hero') ? (
                      <Loader2 className="h-4 w-4 animate-spin" />
                    ) : (
                      <Download className="h-4 w-4" />
                    )}
                    <span>{isCoolingDown('hero') ? 'Downloading...' : downloadLabel}</span>
                  </Button>

                  <div className="flex w-full items-center justify-between gap-3">
                    <OsSwitcher selectedOs={selectedOs} onSelect={setSelectedOs} />

                    <a
                      href="#download"
                      className="flex items-center justify-center gap-1 pr-0.5 text-xs font-medium text-ink-muted underline decoration-ink-muted/60 underline-offset-4 transition hover:text-white hover:decoration-white"
                    >
                      <span>All downloads</span>
                      <ArrowUpRight className="h-3.5 w-3.5" />
                    </a>
                  </div>

                  <p className="pt-1 text-xs text-ink-muted lg:pl-0.5">
                    Open-source desktop software ·{' '}
                    <a
                      href="/privacy"
                      className="text-brand-soft underline underline-offset-4 transition hover:text-white"
                    >
                      Privacy Policy
                    </a>{' '}
                    ·{' '}
                    <a
                      href="/terms"
                      className="text-brand-soft underline underline-offset-4 transition hover:text-white"
                    >
                      Terms of Service
                    </a>
                  </p>
                </div>
              </div>
            </div>
          </div>

          <div className="w-full lg:mt-14 lg:max-w-[620px]">
            <HeroChatPreview />
          </div>
        </div>
      </div>
    </section>
  )
}
