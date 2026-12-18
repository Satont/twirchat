import { useT } from '../../hooks/use-translation'
import { useTheme } from '../../theme/context'
import { SavedAccounts } from '../saved-accounts'
import { Icon } from '../ui/Icons/Icon'
import { Text } from '../ui/Texts/Text'
import { PlatformCard } from './PlatformCard'
import { usePlatformsPanel } from './use-platforms-panel'
import { PLATFORM_ORDER } from './utils'

export function PlatformsPanel() {
  const { t } = useT()
  const theme = useTheme()
  const {
    accounts,
    savedAccounts,
    statuses,
    authLoading,
    startAuth,
    logout,
    copyAuthLink,
    activateAccount,
  } = usePlatformsPanel()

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
      <div style={{ display: 'flex', flexDirection: 'column', gap: 4, paddingLeft: 8 }}>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 10 }}>
          <Icon name="globe" size={30} color={theme.text} />
          <Text style={{ fontSize: 30, fontWeight: 700, color: theme.text }}>
            {t('app.platforms.title')}
          </Text>
        </div>
        <Text style={{ fontSize: 18, color: theme.text2, textDecoration: 'underline' }}>
          {t('app.platforms.subtitle')}
        </Text>
      </div>

      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          flexWrap: 'wrap',
          gap: 16,
          alignItems: 'stretch',
        }}
      >
        {PLATFORM_ORDER.map((platform) => {
          const account = accounts.find((item) => item.platform === platform)
          const platformSavedAccounts = savedAccounts.filter((item) => item.platform === platform)

          return (
            <PlatformCard
              key={platform}
              platform={platform}
              account={account}
              savedAccounts={platformSavedAccounts}
              status={statuses[platform]}
              authLoading={authLoading[platform] ?? false}
              onStartAuth={() => startAuth(platform)}
              onCopyAuthLink={() => copyAuthLink(platform)}
              onLogout={() => logout(platform)}
              onActivateAccount={(accountId) => activateAccount(platform, accountId)}
            />
          )
        })}
      </div>

      <SavedAccounts />
    </div>
  )
}
