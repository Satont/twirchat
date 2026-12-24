import { Columns2, Users } from 'lucide-react'

import { Accordion, AccordionItem } from '@/components/ui/accordion/Accordion'

export function UserCardsAccordion() {
  return (
    <Accordion multiple defaultOpen={[0]}>
      <div className="reveal-item reveal-d3">
        <AccordionItem index={0} title="Profile, notes & message history" icon={Users}>
          <p className="text-xs leading-relaxed text-ink-muted">
            Review past messages in the channel, check account details, leave private moderator
            notes, and trigger timeouts or bans right from the card.
          </p>
        </AccordionItem>
      </div>

      <div className="reveal-item reveal-d4">
        <AccordionItem index={1} title="Pin over chat or pop out" icon={Columns2}>
          <p className="text-xs leading-relaxed text-ink-muted">
            Keep important user cards pinned above your panes while moderating, or open them in a
            dedicated native window alongside your chat.
          </p>
        </AccordionItem>
      </div>
    </Accordion>
  )
}
