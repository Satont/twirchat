import { Fragment } from 'react'

import { OS_OPTIONS } from '@/components/pages/home/consts'
import { DownloadOsIcon } from '@/components/pages/home/download-section/DownloadOsIcon'
import { Divider } from '@/components/ui/dividers/Divider'
import type { OsId } from '@/data/landing'

interface OsSwitcherProps {
  selectedOs: OsId | null
  onSelect: (os: OsId) => void
}

export function OsSwitcher({ selectedOs, onSelect }: OsSwitcherProps) {
  return (
    <div className="inline-flex items-center gap-2 rounded-lg border border-white/10 bg-white/5 p-1 shadow-[0_8px_24px_-10px_rgba(93,88,245,0.45)]">
      {OS_OPTIONS.map((option, index) => (
        <Fragment key={option.id}>
          {index > 0 ? <Divider /> : null}
          <button
            type="button"
            className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition ${
              selectedOs === option.id
                ? 'bg-brand/25 text-white ring-1 ring-brand/60'
                : 'text-ink-muted hover:bg-white/6 hover:text-white'
            }`}
            onClick={() => onSelect(option.id)}
          >
            <DownloadOsIcon os={option.id} />
            <span>{option.label}</span>
          </button>
        </Fragment>
      ))}
    </div>
  )
}
