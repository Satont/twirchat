import { ref } from 'vue'

import type { DownloadArchOption, DownloadTarget } from '@/data/landing'

export function useDownloadSection() {
  const selectedMacArch = ref<'arm64' | 'x64'>('arm64')

  function selectMacArch(id: 'arm64' | 'x64'): void {
    selectedMacArch.value = id
  }

  function activeArchOption(target: DownloadTarget): DownloadArchOption | null {
    const options = target.archOptions
    if (!options?.length) return null
    return options.find((opt) => opt.id === selectedMacArch.value) ?? options[0] ?? null
  }

  return { activeArchOption, selectMacArch, selectedMacArch }
}
