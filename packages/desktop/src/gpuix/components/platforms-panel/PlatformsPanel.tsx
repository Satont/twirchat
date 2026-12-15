import { useT } from '../../hooks/use-translation'
import { useTheme } from '../../theme-context'
import { SavedAccounts } from '../SavedAccounts'
import { Icon } from '../ui/Icon'
import { Text } from '../ui/Text'
import { PlatformCard } from './PlatformCard'
import { usePlatformsPanel } from './use-platforms-panel'
import { PLATFORM_ORDER } from './utils'

export function PlatformsPanel() {
  const { t } = useT()
  const theme = useTheme()
  const { accounts, statuses, authLoading, startAuth, logout } = usePlatformsPanel()

  return (
    <div
      style={{
        flexGrow: 1,
        minHeight: 0,
        overflowY: 'scroll',
        scrollbarColor: theme.scrollbar,
        scrollbarWidth: 4,
        paddingTop: 28,
        paddingBottom: 28,
        paddingLeft: 32,
        paddingRight: 32,
        display: 'flex',
        flexDirection: 'column',
        gap: 24,
      }}
    >
      <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 10 }}>
          <Icon name="globe" size={20} color={theme.text} />
          <Text style={{ fontSize: 20, fontWeight: 700, color: theme.text }}>
            {t('app.platforms.title')}
          </Text>
        </div>
        <Text style={{ fontSize: 13, color: theme.text2 }}>{t('app.platforms.subtitle')}</Text>
      </div>

      <div style={{ display: 'flex', flexDirection: 'row', gap: 16, alignItems: 'stretch' }}>
        {PLATFORM_ORDER.map((platform) => (
          <PlatformCard
            key={platform}
            platform={platform}
            account={accounts.find((account) => account.platform === platform)}
            status={statuses[platform]}
            authLoading={authLoading[platform] ?? false}
            onStartAuth={() => startAuth(platform)}
            onLogout={() => logout(platform)}
          />
        ))}
      </div>

      <SavedAccounts />
    </div>
  )
}
