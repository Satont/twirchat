import { GPUIX_TO_DOM_KEY } from '../../../state/hotkeys'
import { MODIFIER_ONLY_KEYS } from './utils'

interface HotkeyRecordingCaptureProps {
  onFinish: (combo: string | null) => void
}

export function HotkeyRecordingCapture({ onFinish }: HotkeyRecordingCaptureProps) {
  return (
    <anchored deferred occlude position={{ x: 0, y: 0 }} style={{ width: '100%', height: '100%' }}>
      <div
        testId="hotkey-recording-capture"
        autoFocus
        tabIndex={0}
        onClick={() => onFinish(null)}
        onKeyDown={(event) => {
          event.preventDefault()
          event.stopPropagation()
          const rawKey = (event.key ?? '').toLowerCase()
          if (rawKey === 'escape') {
            onFinish(null)
            return
          }
          if (rawKey === '' || MODIFIER_ONLY_KEYS.has(rawKey)) return
          const parts: string[] = []
          if (event.modifiers?.ctrl) parts.push('ctrl')
          if (event.modifiers?.shift) parts.push('shift')
          if (event.modifiers?.alt) parts.push('alt')
          parts.push(GPUIX_TO_DOM_KEY[rawKey] ?? rawKey)
          onFinish(parts.join('+'))
        }}
        style={{
          width: '100%',
          height: '100%',
          pointerEvents: 'auto',
          backgroundColor: 'rgba(0, 0, 0, 0)',
        }}
      />
    </anchored>
  )
}
