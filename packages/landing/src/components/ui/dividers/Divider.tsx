type DividerOrientation = 'vertical' | 'horizontal'

const DIVIDER_ORIENTATION_CLASSES: Record<DividerOrientation, string> = {
  vertical: 'h-4 w-px',
  horizontal: 'h-px w-full',
}

interface DividerProps {
  orientation?: DividerOrientation
}

export function Divider({ orientation = 'vertical' }: DividerProps) {
  return (
    <span
      aria-hidden="true"
      className={`shrink-0 bg-white/12 ${DIVIDER_ORIENTATION_CLASSES[orientation]}`}
    />
  )
}
