import type { Component } from 'vue'

export interface AccordionItemProps {
  title: string
  subtitle?: string
  meta?: string
  description?: string
  icon?: Component
  open?: boolean
  disabled?: boolean
  index?: number
}
