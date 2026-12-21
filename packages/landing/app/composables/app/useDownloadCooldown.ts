import { onUnmounted, ref } from 'vue'

const DEFAULT_COOLDOWN_MS = 4000

export function useDownloadCooldown(durationMs = DEFAULT_COOLDOWN_MS) {
  const active = ref<Record<string, boolean>>({})
  const timers = new Map<string, ReturnType<typeof setTimeout>>()

  function clearKey(key: string): void {
    timers.delete(key)
    active.value = { ...active.value, [key]: false }
  }

  function isCoolingDown(key: string): boolean {
    return Boolean(active.value[key])
  }

  function startCooldown(key: string): void {
    active.value = { ...active.value, [key]: true }
    const prev = timers.get(key)
    if (prev !== undefined) clearTimeout(prev)
    timers.set(
      key,
      setTimeout(() => clearKey(key), durationMs),
    )
  }

  function handleDownloadClick(event: MouseEvent, key: string, href: string): void {
    if (href.startsWith('#')) return
    if (isCoolingDown(key)) {
      event.preventDefault()
      return
    }
    startCooldown(key)
  }

  onUnmounted(() => {
    for (const timer of timers.values()) clearTimeout(timer)
    timers.clear()
  })

  return { isCoolingDown, handleDownloadClick }
}
