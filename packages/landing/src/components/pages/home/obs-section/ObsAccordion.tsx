import { Radio, SlidersHorizontal, Zap } from 'lucide-react'

import { Accordion, AccordionItem } from '@/components/ui/accordion/Accordion'

export function ObsAccordion() {
  return (
    <Accordion multiple defaultOpen={[0]}>
      <div className="reveal-item reveal-d3">
        <AccordionItem index={0} title="Scenes, sources & audio mixer" icon={SlidersHorizontal}>
          <p className="text-xs leading-relaxed text-ink-muted">
            Switch scenes, toggle individual sources, adjust microphone and desktop audio levels,
            and start or stop streaming and recording directly from TwirChat.
          </p>
        </AccordionItem>
      </div>

      <div className="reveal-item reveal-d4">
        <AccordionItem index={1} title="Built-in local OBS chat overlay" icon={Radio}>
          <p className="text-xs leading-relaxed text-ink-muted">
            Copy the ready-made browser source URL (
            <code className="font-mono text-[11px] text-brand-soft">localhost:45823</code>) to put
            live multi-platform chat straight onto your stream with zero external hosting.
          </p>
        </AccordionItem>
      </div>

      <div className="reveal-item reveal-d5">
        <AccordionItem index={2} title="Polls, predictions & stream info" icon={Zap}>
          <p className="text-xs leading-relaxed text-ink-muted">
            Run Twitch polls, predictions, and channel point rewards, and update your Twitch or Kick
            stream titles and categories without opening a browser.
          </p>
        </AccordionItem>
      </div>
    </Accordion>
  )
}
