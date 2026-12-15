import { useT } from '../../hooks/use-translation'
import { useTheme } from '../../theme-context'
import { FormError } from '../ui/Form'
import { Icon } from '../ui/Icon'
import { Skeleton } from '../ui/Skeleton'
import { Text } from '../ui/Text'
import { SavedPlatformRow } from './SavedPlatformRow'
import { useSavedAccounts } from './use-saved-accounts'
import { SAVED_ACCOUNT_PLATFORMS } from './utils'

/** Saved credentials and the currently active identity are deliberately separate. */
export function SavedAccounts() {
  const { t } = useT()
  const theme = useTheme()
  const { active, saved, busy, loading, error, setActiveAccount, forgetAccount } =
    useSavedAccounts()

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 4, paddingLeft: 8 }}>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 10 }}>
          <Icon name="users" size={18} color={theme.text} />
          <Text
            style={{
              fontSize: 20,
              fontWeight: 700,
              color: theme.text,
            }}
          >
            {t('app.accounts.title')}
          </Text>
        </div>
        <Text
          style={{
            fontSize: 12,
            color: theme.text2,
            textDecoration: 'underline',
          }}
        >
          {t('app.accounts.description')}
        </Text>
      </div>

      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          paddingLeft: 8,
          paddingRight: 20,
          paddingTop: 6,
          paddingBottom: 6,
          borderWidth: 1,
          borderColor: theme.border,
          borderRadius: 12,
          backgroundColor: theme.surface,
        }}
      >
        <FormError>{error}</FormError>

        {loading ? (
          <div
            style={{
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
              paddingTop: 14,
              paddingBottom: 14,
            }}
          >
            {SAVED_ACCOUNT_PLATFORMS.map((platform) => (
              <Skeleton key={platform} variant="card" height={60} />
            ))}
          </div>
        ) : null}

        {SAVED_ACCOUNT_PLATFORMS.map((platform, index) => {
          const activeAccount = active.find((account) => account.platform === platform)
          const accounts = saved.filter((account) => account.platform === platform)

          return (
            <div key={platform} style={{ display: 'flex', flexDirection: 'column' }}>
              {index > 0 ? <div style={{ height: 1, backgroundColor: theme.border }} /> : null}
              <SavedPlatformRow
                platform={platform}
                activeAccount={activeAccount}
                accounts={accounts}
                busy={busy === platform}
                onUseAnonymously={() => setActiveAccount(platform, null)}
                onActivate={(accountId) => setActiveAccount(platform, accountId)}
                onForget={(accountId) => forgetAccount(platform, accountId)}
              />
            </div>
          )
        })}
      </div>
    </div>
  )
}
