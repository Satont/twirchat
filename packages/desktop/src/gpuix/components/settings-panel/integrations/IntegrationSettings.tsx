import { useT } from '../../../hooks/use-translation'
import { useTheme } from '../../../theme/context'
import { Text } from '../../ui/Texts/Text'

export function IntegrationSettings() {
  const theme = useTheme()
  const { t } = useT()

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12, minWidth: 0 }}>
      <Text style={{ fontSize: 12, color: theme.text2 }}>{t('integrationSettings.intro')}</Text>
      <Text style={{ fontSize: 12, color: theme.text2 }}>{t('integrationSettings.empty')}</Text>
    </div>
  )
}
