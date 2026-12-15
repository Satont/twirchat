import { createStore, type Store } from '../../state/create-store'
import { persistentResource } from '../../state/persistent-resources'
import type { DesktopApi } from '../backend/api'

export interface SystemFontsState {
  readonly status: 'idle' | 'loading' | 'ready' | 'error'
  readonly fonts: readonly string[]
}

const INITIAL_STATE: SystemFontsState = {
  status: 'idle',
  fonts: [],
}

declare module '../../state/persistent-resources' {
  interface PersistentResources {
    systemFontsStore: Store<SystemFontsState>
  }
}

export const systemFontsStore = persistentResource('systemFontsStore', () =>
  createStore<SystemFontsState>(INITIAL_STATE),
)

let pendingLoad: Promise<readonly string[]> | null = null

export async function loadSystemFonts(
  api: Partial<Pick<DesktopApi, 'getSystemFonts'>>,
  options?: { refresh?: boolean },
): Promise<readonly string[]> {
  const refresh = options?.refresh === true
  const current = systemFontsStore.get()
  if (!refresh && current.status === 'ready') return current.fonts
  if (pendingLoad) return pendingLoad

  if (!api.getSystemFonts) {
    systemFontsStore.set({ status: 'ready', fonts: [] })
    return []
  }

  systemFontsStore.set({ status: 'loading', fonts: current.fonts })
  const request = api
    .getSystemFonts({ refresh })
    .then((fonts) => {
      systemFontsStore.set({ status: 'ready', fonts })
      return fonts
    })
    .catch(() => {
      systemFontsStore.set({ status: 'error', fonts: current.fonts })
      return current.fonts
    })
    .finally(() => {
      if (pendingLoad === request) pendingLoad = null
    })

  pendingLoad = request
  return request
}
