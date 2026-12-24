export type HighlightIcon = 'feather' | 'sliders' | 'smile'

export interface HighlightItem {
  id: string
  icon: HighlightIcon
  title: string
  description: string
}
