import { hexMix } from '../format'
import type { IconName } from '../icons'
import { withAlpha, type Theme } from '../theme'
import { useTheme } from '../theme/context'
import { Icon } from './Icon'
import { Text } from './Text'

export type UserCardTab = 'profile' | 'actions' | 'notes' | 'history'

interface TabConfig {
  id: UserCardTab
  label: string
  icon: IconName
}

const TABS: readonly TabConfig[] = [
  { id: 'profile', label: 'Profile', icon: 'users' },
  { id: 'actions', label: 'Actions', icon: 'sliders' },
  { id: 'notes', label: 'Notes', icon: 'pencil' },
  { id: 'history', label: 'History', icon: 'clock' },
]

function userCardWellColor(theme: Theme): string {
  return theme.isLight ? theme.fill : hexMix(theme.accent.deep, theme.bg, 0.05)
}

function accentGradient(theme: Theme): string {
  return `linear-gradient(135deg, ${theme.accent.primary} 0%, ${theme.accent.deep} 100%)`
}

function accentGlow(theme: Theme): string {
  return `0px 0px 14px 0px ${withAlpha(theme.accent.primary, 0.32)}`
}

export interface UserCardTabsProps {
  tab: UserCardTab
  setTab: (tab: UserCardTab) => void
}

export function UserCardTabs({ tab, setTab }: UserCardTabsProps) {
  const theme = useTheme()
  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'row',
        flexWrap: 'wrap',
        gap: 4,
        marginBottom: 16,
        padding: 4,
        borderRadius: 12,
        borderWidth: 1,
        borderColor: theme.hairline,
        backgroundColor: userCardWellColor(theme),
      }}
    >
      {TABS.map(({ id, label, icon }) => {
        const active = tab === id
        return (
          <div
            key={id}
            testId={`user-card-tab-${id}`}
            tabIndex={0}
            onClick={() => setTab(id)}
            onKeyDown={(event) => {
              if (event.key === 'enter' || event.key === 'space') {
                event.preventDefault()
                setTab(id)
              }
            }}
            style={{
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              justifyContent: 'center',
              gap: 6,
              flexGrow: 1,
              flexBasis: 140,
              minHeight: 36,
              paddingTop: 8,
              paddingBottom: 8,
              paddingLeft: 10,
              paddingRight: 10,
              borderRadius: 9,
              background: active ? accentGradient(theme) : 'transparent',
              borderWidth: 1,
              borderColor: active ? theme.accent.deep : 'transparent',
              boxShadow: active ? accentGlow(theme) : undefined,
              cursor: 'pointer',
              userSelect: 'none',
            }}
          >
            <Icon name={icon} size={14} color={active ? theme.accent.onDeep : theme.text2} />
            <Text
              style={{
                fontSize: 12,
                fontWeight: active ? 700 : 600,
                textAlign: 'center',
                color: active ? theme.accent.onDeep : theme.text2,
              }}
            >
              {label}
            </Text>
          </div>
        )
      })}
    </div>
  )
}
