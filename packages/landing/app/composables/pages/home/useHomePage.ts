import { computed, onMounted, ref } from 'vue'

import type { ChatDensityMode } from '@/components/app/chat-density-preview'
import {
  DEFAULT_DOWNLOAD_HREF,
  DEFAULT_DOWNLOAD_LABEL,
  HERO_DOWNLOAD_HREF,
  HERO_DOWNLOAD_LABEL,
} from '@/components/pages/home/consts'
import { detectClientOs } from '@/components/pages/home/utils'
import { THEME_PRESETS } from '@/data/landing'
import type { OsId } from '@/data/landing'

export function useHomePage() {
  const selectedThemeId = ref<string>(THEME_PRESETS[0]?.id ?? 'default-dark')
  const selectedDensityMode = ref<ChatDensityMode>('standard')
  const selectedOs = ref<OsId | null>(null)
  const activeThemePreset = computed(() => findTheme(selectedThemeId.value))
  const heroDownloadHref = computed(() => getDownloadHref(selectedOs.value))
  const heroDownloadLabel = computed(() => getDownloadLabel(selectedOs.value))
  onMounted(() => {
    selectedOs.value = detectClientOs()
  })
  return {
    activeThemePreset,
    heroDownloadHref,
    heroDownloadLabel,
    selectDensityMode: makeSelectDensityMode(selectedDensityMode),
    selectOs: makeSelectOs(selectedOs),
    selectTheme: makeSelectTheme(selectedThemeId),
    selectedDensityMode,
    selectedOs,
    selectedThemeId,
  }
}

function findTheme(id: string) {
  return THEME_PRESETS.find((preset) => preset.id === id) ?? THEME_PRESETS[0]
}

function getDownloadHref(os: OsId | null): string {
  return os ? HERO_DOWNLOAD_HREF[os] : DEFAULT_DOWNLOAD_HREF
}

function getDownloadLabel(os: OsId | null): string {
  return os ? HERO_DOWNLOAD_LABEL[os] : DEFAULT_DOWNLOAD_LABEL
}

function makeSelectTheme(selectedThemeId: { value: string }) {
  return (id: string): void => {
    selectedThemeId.value = id
  }
}

function makeSelectDensityMode(selectedDensityMode: { value: ChatDensityMode }) {
  return (mode: ChatDensityMode): void => {
    selectedDensityMode.value = mode
  }
}

function makeSelectOs(selectedOs: { value: OsId | null }) {
  return (os: OsId): void => {
    selectedOs.value = os
  }
}
