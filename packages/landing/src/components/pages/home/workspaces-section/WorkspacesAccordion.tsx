import { Search, Sparkles, Users } from 'lucide-react'

import { Accordion, AccordionItem } from '@/components/ui/accordion/Accordion'

export function WorkspacesAccordion() {
  return (
    <Accordion multiple defaultOpen={[0]}>
      <div className="reveal-item reveal-d3">
        <AccordionItem index={0} title="Multi-account per pane" icon={Users}>
          <p className="text-xs leading-relaxed text-ink-muted">
            Open the same chat in two panes and send as{' '}
            <code className="text-brand-soft">@pixelharbor</code> on the left and{' '}
            <code className="text-brand-soft">@harbormod</code> on the right.
          </p>
        </AccordionItem>
      </div>

      <div className="reveal-item reveal-d4">
        <AccordionItem index={1} title="7TV, BTTV & FFZ built in" icon={Sparkles}>
          <p className="text-xs leading-relaxed text-ink-muted">
            Platform emotes, favorites, emote and command completion, replies, and 7TV name paints
            out of the box.
          </p>
        </AccordionItem>
      </div>

      <div className="reveal-item reveal-d5">
        <AccordionItem index={2} title="Filters, search & translation" icon={Search}>
          <p className="text-xs leading-relaxed text-ink-muted">
            Highlights, ignores, mention alerts, history export, and automatic message translation
            across open chats.
          </p>
        </AccordionItem>
      </div>
    </Accordion>
  )
}
