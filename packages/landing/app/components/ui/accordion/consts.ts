import type { InjectionKey } from 'vue'

export interface AccordionContext {
  toggle: (index: number) => void
  isOpen: (index: number) => boolean
}

export const accordionContextKey: InjectionKey<AccordionContext> = Symbol('accordion')
