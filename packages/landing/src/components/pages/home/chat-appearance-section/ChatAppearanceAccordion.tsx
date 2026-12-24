import { SlidersHorizontal, Sparkles } from 'lucide-react'

import { Accordion, AccordionItem } from '@/components/ui/accordion/Accordion'

export function ChatAppearanceAccordion() {
  return (
    <Accordion multiple defaultOpen={[0]}>
      <div className="reveal-item reveal-d3">
        <AccordionItem index={0} title="Clean header, pinnable toolbar" icon={SlidersHorizontal}>
          <p className="text-xs leading-relaxed text-ink-muted">
            Chat history, activities, whispers, filters, search, and chatters live inside the ⋯ menu
            by default — pin only the ones you actually reach for during a stream.
          </p>
        </AccordionItem>
      </div>

      <div className="reveal-item reveal-d4">
        <AccordionItem index={1} title="Live-updating display controls" icon={Sparkles}>
          <p className="text-xs leading-relaxed text-ink-muted">
            Resize fonts with Ctrl + scroll, pick any bundled or system font, toggle color stripes,
            avatars, badges, timestamps, and borders, or switch Modern &amp; Compact on the fly.
          </p>
        </AccordionItem>
      </div>
    </Accordion>
  )
}
