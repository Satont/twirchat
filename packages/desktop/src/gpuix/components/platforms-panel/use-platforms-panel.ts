import type { Platform } from '@twirchat/shared/types'
import { useCallback, useEffect, useState } from 'react'

import { useBackend, useBackendEvent } from '../../backend-context'
import { runUiTask } from '../../hooks/run-ui-task'
import { useT } from '../../hooks/use-translation'
import { platformLabel } from '../../platforms'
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
  const [savedAccounts, setSavedAccounts] = useState(accounts)
  const [authLoading, setAuthLoading] = useState<AuthLoadingState>({})

  const reloadAccounts = useCallback(async () => {
    const [all, selected] = await Promise.all([api.getSavedAccounts(), api.getAccounts()])
    setSavedAccounts(all)
    accountsStore.set(selected)
  }, [api])

  useEffect(() => {
    void reloadAccounts().catch((error) => {
      showNotice('error', error instanceof Error ? error.message : String(error))
    })
  }, [reloadAccounts])

  useBackendEvent('accounts_changed', () => {
    void reloadAccounts().catch((error) => {
      showNotice('error', error instanceof Error ? error.message : String(error))
    })
  })

  useBackendEvent('auth_success', ({ displayName }) => {
    void reloadAccounts().catch(() => undefined)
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
      await reloadAccounts()
    }
  }

  async function copyAuthLink(platform: Platform) {
    const { url } = await api.authLink({ platform, windowScope })
    await api.copyText({ text: url })
    showNotice('success', t('app.accounts.linkCopied', { platform: platformLabel(platform) }), 3000)
  }

  async function activateAccount(platform: Platform, accountId: string) {
    try {
      await api.setActiveAccount({ platform, accountId })
    } catch (error) {
      showNotice('error', error instanceof Error ? error.message : String(error))
    } finally {
      await reloadAccounts()
    }
  }

  return {
    accounts,
    savedAccounts,
    statuses,
    authLoading,
    startAuth: (platform: Platform) => runUiTask(startAuth(platform)),
    logout: (platform: Platform) => runUiTask(logout(platform)),
    copyAuthLink: (platform: Platform) => runUiTask(copyAuthLink(platform)),
    activateAccount: (platform: Platform, accountId: string) =>
      runUiTask(activateAccount(platform, accountId)),
  }
}
