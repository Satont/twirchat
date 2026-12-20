export type SectionHeaderAlign = 'left' | 'center'

export interface SectionHeaderProps {
  eyebrow?: string
  title: string
  description?: string
  align?: SectionHeaderAlign
}
