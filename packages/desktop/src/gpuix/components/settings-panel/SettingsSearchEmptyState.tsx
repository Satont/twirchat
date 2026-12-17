import { useT } from '../../hooks/use-translation'
import { useTheme } from '../../theme-context'
import { Text } from '../ui/Texts/Text'

export function SettingsSearchEmptyState() {
  const theme = useTheme()
  const { t } = useT()

  return (
    <div
      testId="settings-search-empty"
      style={{
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        padding: 24,
        gap: 12,
      }}
    >
      <Text style={{ color: theme.text, fontSize: 16, fontWeight: 800 }}>
        {t('settings.search.emptyTitle').toUpperCase()}
      </Text>
      <Text
        style={{ color: theme.text2, fontSize: 12, fontWeight: 400, textDecoration: 'underline' }}
      >
        {t('settings.search.emptyHint')}
      </Text>
    </div>
  )
}
