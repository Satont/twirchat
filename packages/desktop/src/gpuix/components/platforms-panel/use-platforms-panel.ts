import type { Platform } from '@twirchat/shared/types'
import { useState } from 'react'

import { useBackend, useBackendEvent } from '../../backend-context'
import { runUiTask } from '../../hooks/run-ui-task'
import { useT } from '../../hooks/use-translation'
import { accountsStore } from '../../state/accounts'
import { channelStatusStore, showNotice } from '../../state/app'
import { useStore } from '../../state/use-store'
import { useWindowScope } from '../../state/window-scope'
import type { AuthLoadingState } from './types'

export function usePlatformsPanel() {
  const { api } = useBackend()
  const { t } = useT()
  const windowScope = useWindowScope()
  const accounts = useStore(accountsStore)
  const statuses = useStore(channelStatusStore)
  const [authLoading, setAuthLoading] = useState<AuthLoadingState>({})

  useBackendEvent('auth_success', ({ displayName }) => {
    runUiTask(api.getAccounts().then((updated) => accountsStore.set(updated)))
    showNotice('success', t('app.platforms.connectedAs', { name: displayName }), 4000)
  })

  useBackendEvent('auth_error', ({ error }) => {
    showNotice('error', error, 4000)
  })

  async function startAuth(platform: Platform) {
    setAuthLoading((current) => ({ ...current, [platform]: true }))
    try {
      await api.authStart({ platform, windowScope })
    } catch (error) {
      showNotice('error', error instanceof Error ? error.message : String(error))
    } finally {
      setAuthLoading((current) => ({ ...current, [platform]: false }))
    }
  }

  async function logout(platform: Platform) {
    try {
      await api.authLogout({ platform })
    } catch (error) {
      showNotice('error', error instanceof Error ? error.message : String(error))
    } finally {
      accountsStore.set(await api.getAccounts())
    }
  }

  return {
    accounts,
    statuses,
    authLoading,
    startAuth: (platform: Platform) => runUiTask(startAuth(platform)),
    logout: (platform: Platform) => runUiTask(logout(platform)),
  }
}
