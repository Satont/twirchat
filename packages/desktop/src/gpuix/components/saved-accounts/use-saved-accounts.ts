import type { Account, Platform } from '@twirchat/shared/types'
import { useCallback, useEffect, useRef, useState } from 'react'

import { useBackend, useBackendEvent } from '../../backend-context'
import { runUiTask } from '../../hooks/run-ui-task'
import { accountsStore } from '../../state/accounts'
import { useStore } from '../../state/use-store'

export function useSavedAccounts() {
  const { api } = useBackend()
  const active = useStore(accountsStore)
  const [saved, setSaved] = useState<Account[]>([])
  const [busy, setBusy] = useState<Platform | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const lifetime = useRef({ generation: 0, mounted: true }).current

  const reload = useCallback(async (): Promise<void> => {
    const request = ++lifetime.generation
    const [all, selected] = await Promise.all([api.getSavedAccounts(), api.getAccounts()])
    if (lifetime.mounted && lifetime.generation === request) {
      setSaved(all)
      accountsStore.set(selected)
      setLoading(false)
    }
  }, [api, lifetime])

  useEffect(() => {
    lifetime.mounted = true
    void reload().catch((cause) => {
      if (lifetime.mounted) {
        setError(String(cause))
        setLoading(false)
      }
    })
    return () => {
      lifetime.mounted = false
      lifetime.generation++
    }
  }, [reload, lifetime])

  useBackendEvent('accounts_changed', () => {
    void reload().catch((cause) => {
      if (lifetime.mounted) setError(String(cause))
    })
  })

  useBackendEvent('auth_success', () => {
    void reload().catch((cause) => {
      if (lifetime.mounted) setError(String(cause))
    })
  })

  async function run(platform: Platform, action: () => Promise<void>): Promise<void> {
    if (busy) return
    setBusy(platform)
    setError('')
    try {
      await action()
    } catch (cause) {
      if (lifetime.mounted) setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      try {
        await reload()
      } catch (cause) {
        if (lifetime.mounted) setError(String(cause))
      }
      if (lifetime.mounted) setBusy(null)
    }
  }

  return {
    active,
    saved,
    busy,
    loading,
    error,
    setActiveAccount: (platform: Platform, accountId: string | null) =>
      runUiTask(run(platform, () => api.setActiveAccount({ platform, accountId }))),
    forgetAccount: (platform: Platform, accountId: string) =>
      runUiTask(run(platform, () => api.forgetAccount({ accountId }))),
  }
}
