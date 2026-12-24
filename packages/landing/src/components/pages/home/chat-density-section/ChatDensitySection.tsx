import { AlignJustify, LayoutList } from 'lucide-react'
import { useState } from 'react'

import { ChatDensityPreview } from '@/components/app/chat-density-preview/ChatDensityPreview'
import { DENSITY_MODES } from '@/components/app/chat-density-preview/consts'
import type { ChatDensityMode } from '@/components/app/chat-density-preview/types'
import { AccordionItem } from '@/components/ui/accordion/Accordion'
import { SectionHeader } from '@/components/ui/section-headers/SectionHeader'

export function ChatDensitySection() {
  const [selectedMode, setSelectedMode] = useState<ChatDensityMode>('standard')

  return (
    <section id="chat-density" className="relative overflow-hidden py-20 lg:py-28">
      <div className="pointer-events-none absolute top-10 right-10 h-16 w-16 lg:top-14 lg:right-16">
        <span className="section-wave section-wave-4" />
        <span className="section-wave section-wave-3" />
        <span className="section-wave section-wave-2" />
        <span className="section-wave section-wave-1" />
      </div>
      <div className="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
        <SectionHeader
          title="Layouts"
          description="Switch instantly between spacious two-line messages and Chatterino-style single-line density. Pick the rhythm that fits your stream without restarting or losing scroll."
        />
        <div className="mt-10 grid grid-cols-1 items-stretch gap-10 lg:grid-cols-12 lg:gap-12">
          <div className="flex flex-col justify-between gap-6 lg:col-span-5">
            <div className="flex flex-col gap-3">
              {DENSITY_MODES.map((option, idx) => (
                <div key={option.id} className={`reveal-item reveal-d${idx + 3}`}>
                  <AccordionItem
                    title={option.label}
                    subtitle={option.tagline}
                    meta={option.meta}
                    icon={option.id === 'standard' ? LayoutList : AlignJustify}
                    open={selectedMode === option.id}
                    onToggle={() => setSelectedMode(option.id)}
                  >
                    <p className="text-xs leading-relaxed text-ink-muted">{option.description}</p>
                  </AccordionItem>
                </div>
              ))}
            </div>
          </div>

          <div className="reveal-item reveal-d3 relative lg:col-span-7">
            <div className="pointer-events-none absolute -inset-6 rounded-[2rem] bg-[radial-gradient(ellipse_at_center,rgba(139,92,246,0.16),transparent_68%)] blur-2xl" />
            <ChatDensityPreview mode={selectedMode} />
          </div>
        </div>
      </div>
    </section>
  )
}
