import type { ComparisonClient, ComparisonRow } from './types'

export const COMPARISON_CLIENTS: ComparisonClient[] = [
  {
    id: 'twirchat',
    name: 'TwirChat',
    subtitle: 'Native GPUI client',
    highlighted: true,
  },
  {
    id: 'chatterino7',
    name: 'Chatterino7',
    subtitle: '7TV fork of Chatterino 2',
  },
  {
    id: 'chatterinoPlus',
    name: 'Chatterino+',
    subtitle: 'chat.eblo.id',
  },
  {
    id: 'leafyrino',
    name: 'Leafyrino',
    subtitle: 'Chatterino7 fork',
  },
]

export const COMPARISON_ROWS: ComparisonRow[] = [
  {
    feature: 'Multi-platform (Twitch, Kick, VK Video Live, YouTube)',
    twirchat: { status: 'yes', label: 'All 4' },
    chatterino7: { status: 'partial', label: 'Twitch only' },
    chatterinoPlus: { status: 'partial', label: 'Twitch only' },
    leafyrino: { status: 'partial', label: 'Twitch only' },
  },
  {
    feature: 'Unified multi-platform feed (My channels)',
    twirchat: { status: 'yes' },
    chatterino7: { status: 'no' },
    chatterinoPlus: { status: 'no' },
    leafyrino: { status: 'no' },
  },
  {
    feature: '7TV, BTTV, FFZ emotes & 7TV name paints',
    twirchat: { status: 'yes' },
    chatterino7: { status: 'yes' },
    chatterinoPlus: { status: 'yes' },
    leafyrino: { status: 'yes' },
  },
  {
    feature: 'Per-pane sender account switcher',
    twirchat: { status: 'yes' },
    chatterino7: { status: 'partial', label: 'Global only' },
    chatterinoPlus: { status: 'partial', label: 'Global only' },
    leafyrino: { status: 'partial', label: 'Global only' },
  },
  {
    feature: 'Standard & Compact chat views',
    twirchat: { status: 'yes', label: 'Both' },
    chatterino7: { status: 'partial', label: 'Compact only' },
    chatterinoPlus: { status: 'partial', label: 'Compact only' },
    leafyrino: { status: 'partial', label: 'Compact only' },
  },
  {
    feature: 'Inline Twitch AutoMod (Allow / Deny)',
    twirchat: { status: 'yes' },
    chatterino7: { status: 'yes' },
    chatterinoPlus: { status: 'yes' },
    leafyrino: { status: 'yes' },
  },
  {
    feature: 'DonationAlerts & DonatePay inside chat',
    twirchat: { status: 'yes', label: 'DA & DonatePay' },
    chatterino7: { status: 'no' },
    chatterinoPlus: { status: 'partial', label: 'Partial' },
    leafyrino: { status: 'no' },
  },
  {
    feature: 'Built-in OBS Remote & local chat overlay',
    twirchat: { status: 'yes' },
    chatterino7: { status: 'no' },
    chatterinoPlus: { status: 'no' },
    leafyrino: { status: 'no' },
  },
  {
    feature: 'Bot command autocomplete (Twir, JeetBot, Nightbot, etc.)',
    twirchat: { status: 'yes', label: '6 bots' },
    chatterino7: { status: 'no' },
    chatterinoPlus: { status: 'no' },
    leafyrino: { status: 'no' },
  },
  {
    feature: 'Built-in automatic message translation',
    twirchat: { status: 'yes' },
    chatterino7: { status: 'no' },
    chatterinoPlus: { status: 'no' },
    leafyrino: { status: 'no' },
  },
  {
    feature: 'Custom 5-color themes & live presets',
    twirchat: { status: 'yes', label: '6 presets + Custom' },
    chatterino7: { status: 'partial', label: 'Basic' },
    chatterinoPlus: { status: 'partial', label: 'Basic' },
    leafyrino: { status: 'partial', label: 'Basic' },
  },
  {
    feature: 'Cross-platform native app (Windows, macOS, Linux)',
    twirchat: { status: 'yes' },
    chatterino7: { status: 'yes' },
    chatterinoPlus: { status: 'yes' },
    leafyrino: { status: 'yes' },
  },
]
