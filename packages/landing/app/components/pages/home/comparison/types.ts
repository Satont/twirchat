export type CellStatus = 'yes' | 'partial' | 'no'

export interface ComparisonCell {
  status: CellStatus
  label?: string
}

export interface ComparisonClient {
  id: 'twirchat' | 'chatterino7' | 'chatterinoPlus' | 'leafyrino'
  name: string
  subtitle: string
  highlighted?: boolean
}

export interface ComparisonRow {
  title: string
  description: string
  twirchat: ComparisonCell
  chatterino7: ComparisonCell
  chatterinoPlus: ComparisonCell
  leafyrino: ComparisonCell
}
