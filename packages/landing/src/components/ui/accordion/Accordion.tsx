import { ChevronDown } from 'lucide-react'
import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useState,
  type ComponentType,
  type ReactNode,
} from 'react'

interface AccordionContextValue {
  toggle: (index: number) => void
  isOpen: (index: number) => boolean
}

const AccordionContext = createContext<AccordionContextValue | null>(null)
const EMPTY_DEFAULT_OPEN: readonly number[] = []

interface AccordionProps {
  multiple?: boolean
  defaultOpen?: readonly number[]
  children: ReactNode
}

export function Accordion({
  multiple = false,
  defaultOpen = EMPTY_DEFAULT_OPEN,
  children,
}: AccordionProps) {
  const [openItems, setOpenItems] = useState<Set<number>>(() => new Set(defaultOpen))

  const toggle = useCallback(
    (index: number) => {
      setOpenItems((prev) => {
        const next = new Set(prev)
        if (multiple) {
          if (next.has(index)) next.delete(index)
          else next.add(index)
          return next
        }
        return next.has(index) ? new Set() : new Set([index])
      })
    },
    [multiple],
  )

  const isOpen = useCallback((index: number) => openItems.has(index), [openItems])
  const contextValue = useMemo(() => ({ toggle, isOpen }), [toggle, isOpen])

  return (
    <AccordionContext.Provider value={contextValue}>
      <div className="flex flex-col gap-3">{children}</div>
    </AccordionContext.Provider>
  )
}

interface AccordionItemProps {
  title: string
  subtitle?: string
  description?: string
  meta?: string
  icon?: ComponentType<{ className?: string }>
  open?: boolean
  disabled?: boolean
  index?: number
  onToggle?: (next: boolean) => void
  children?: ReactNode
}

export function AccordionItem({
  title,
  subtitle,
  description,
  meta,
  icon: IconComponent,
  open = false,
  disabled = false,
  index,
  onToggle,
  children,
}: AccordionItemProps) {
  const context = useContext(AccordionContext)
  const isOpen = index !== undefined && context ? context.isOpen(index) : open

  function handleClick(): void {
    if (disabled) return
    if (index !== undefined && context) {
      context.toggle(index)
      return
    }
    onToggle?.(!open)
  }

  return (
    <div className="rounded-2xl border border-white/8 bg-surface">
      <button
        type="button"
        className="flex w-full cursor-pointer items-center gap-3 p-4 text-left transition hover:bg-white/[0.02] disabled:cursor-default"
        aria-expanded={isOpen}
        disabled={disabled}
        onClick={handleClick}
      >
        {IconComponent ? (
          <span className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft">
            <IconComponent className="h-4 w-4" />
          </span>
        ) : null}
        <span className="min-w-0 flex-1">
          <span className="block text-sm font-semibold text-white">{title}</span>
          {subtitle ? <span className="block text-[11px] text-ink-subtle">{subtitle}</span> : null}
        </span>
        {meta ? (
          <span className="shrink-0 rounded-md border border-white/10 bg-white/5 px-2 py-0.5 font-mono text-[10px] text-ink-muted">
            {meta}
          </span>
        ) : null}
        <ChevronDown
          className={`h-4 w-4 shrink-0 text-ink-muted transition-transform duration-200 ${isOpen ? 'rotate-180' : ''}`}
        />
      </button>

      <div
        className={`grid transition-[grid-template-rows,opacity] duration-300 ease-out ${
          isOpen ? 'grid-rows-[1fr] opacity-100' : 'grid-rows-[0fr] opacity-0'
        }`}
      >
        <div className="overflow-hidden">
          <div className="px-4 pb-4">
            {description ? (
              <p className="text-xs leading-relaxed text-ink-muted">{description}</p>
            ) : null}
            {children}
          </div>
        </div>
      </div>
    </div>
  )
}
