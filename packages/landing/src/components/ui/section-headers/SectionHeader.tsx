interface SectionHeaderProps {
  title: string
  eyebrow?: string
  description?: string
  align?: 'left' | 'center'
}

export function SectionHeader({ title, eyebrow, description }: SectionHeaderProps) {
  return (
    <div>
      {eyebrow ? (
        <div className="mb-3 inline-flex items-center gap-2 font-mono text-xs font-medium tracking-widest text-brand-soft uppercase">
          <span className="h-1.5 w-1.5 rounded-full bg-brand" />
          <span>{eyebrow}</span>
        </div>
      ) : null}
      <h2
        data-circuit-anchor
        className="reveal-item reveal-d1 flex text-2xl font-bold tracking-tight text-white sm:text-3xl lg:text-4xl"
      >
        {title}
      </h2>
      {description ? (
        <p className="reveal-item reveal-d2 mt-3 text-base leading-relaxed text-ink-muted">
          {description}
        </p>
      ) : null}
    </div>
  )
}
