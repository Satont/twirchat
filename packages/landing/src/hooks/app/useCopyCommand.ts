import { useCallback, useEffect, useRef, useState } from 'react'

const DEFAULT_RESET_MS = 2000

export function useCopyCommand(resetMs = DEFAULT_RESET_MS) {
  const [copiedCommand, setCopiedCommand] = useState<string | null>(null)
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  const isCopied = useCallback(
    (command: string): boolean => copiedCommand === command,
    [copiedCommand],
  )

  const copyCommand = useCallback(
    (command: string): void => {
      if (typeof navigator === 'undefined' || !navigator.clipboard) return

      navigator.clipboard
        .writeText(command)
        .then(() => {
          setCopiedCommand(command)
          if (timerRef.current !== null) clearTimeout(timerRef.current)
          timerRef.current = setTimeout(() => {
            timerRef.current = null
            setCopiedCommand(null)
          }, resetMs)
          return undefined
        })
        .catch(() => {
          setCopiedCommand(null)
        })
    },
    [resetMs],
  )

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) clearTimeout(timerRef.current)
    }
  }, [])

  return { isCopied, copyCommand }
}
