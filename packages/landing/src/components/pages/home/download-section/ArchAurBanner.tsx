import { ArrowUpRight, Check, Copy, Terminal } from 'lucide-react'
import { useState } from 'react'

import { Card } from '@/components/ui/cards/Card'
import {
  ARCH_GUIDE_URL,
  AUR_HELPER_COMMANDS,
  AUR_HELPER_IDS,
  AUR_PACKAGE_NAME,
  AUR_PACKAGE_URL,
  type AurHelperId,
} from '@/data/landing'
import { useCopyCommand } from '@/hooks/app/useCopyCommand'

export function ArchAurBanner() {
  const [selectedHelper, setSelectedHelper] = useState<AurHelperId>('yay')
  const { isCopied, copyCommand } = useCopyCommand()

  const command = AUR_HELPER_COMMANDS[selectedHelper]
  const copied = isCopied(command)

  return (
    <Card className="reveal-item reveal-d6 mt-5">
      <div className="flex flex-col gap-4 lg:flex-row lg:items-center lg:justify-between">
        <div className="flex min-w-0 items-start gap-3 sm:items-center">
          <span className="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-white/10 bg-surface-elevated text-ink-secondary">
            <Terminal className="h-4 w-4" />
          </span>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="text-base font-semibold text-white">Arch Linux (AUR)</h3>
              <a
                href={AUR_PACKAGE_URL}
                target="_blank"
                rel="noopener noreferrer"
                className="inline-flex items-center gap-1 rounded-md border border-brand/35 bg-brand/15 px-2 py-0.5 font-mono text-[11px] font-medium text-brand-soft transition-colors hover:border-brand/60 hover:text-white"
              >
                <span>{AUR_PACKAGE_NAME}</span>
                <ArrowUpRight className="h-3 w-3" />
              </a>
            </div>
            <p className="mt-1 text-xs text-ink-muted">
              Install and update via your AUR helper, or see the{' '}
              <a
                href={ARCH_GUIDE_URL}
                target="_blank"
                rel="noopener noreferrer"
                className="text-ink-secondary underline decoration-white/30 underline-offset-3 transition-colors hover:text-white hover:decoration-white"
              >
                Arch Linux guide
              </a>{' '}
              for <code className="font-mono text-[11px] text-ink-secondary">makepkg</code> and{' '}
              <code className="font-mono text-[11px] text-ink-secondary">pacman</code>.
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2.5 lg:shrink-0">
          <div
            className="inline-flex shrink-0 items-center rounded-lg border border-white/8 bg-surface-elevated p-0.5"
            role="group"
            aria-label="AUR helper"
          >
            {AUR_HELPER_IDS.map((helperId) => (
              <button
                key={helperId}
                type="button"
                aria-pressed={selectedHelper === helperId}
                className={`cursor-pointer rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                  selectedHelper === helperId
                    ? 'bg-white/12 text-white'
                    : 'text-ink-muted hover:text-white'
                }`}
                onClick={() => setSelectedHelper(helperId)}
              >
                {helperId}
              </button>
            ))}
          </div>

          <div className="flex min-w-0 flex-1 items-center justify-between gap-3 rounded-xl border border-white/10 bg-canvas/80 px-3.5 py-2 sm:flex-initial">
            <code className="truncate font-mono text-xs text-ink-secondary">
              <span className="mr-2 select-none text-ink-subtle">$</span>
              {command}
            </code>
            <button
              type="button"
              aria-label={copied ? 'Copied command' : `Copy ${command}`}
              className="inline-flex shrink-0 cursor-pointer items-center gap-1.5 rounded-md border border-white/10 bg-surface-elevated px-2 py-1 text-[11px] font-medium text-ink-secondary transition-colors hover:bg-surface-hover hover:text-white"
              onClick={() => copyCommand(command)}
            >
              {copied ? (
                <>
                  <Check className="h-3.5 w-3.5 text-success" />
                  <span className="text-success">Copied</span>
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5" />
                  <span>Copy</span>
                </>
              )}
            </button>
          </div>
        </div>
      </div>
    </Card>
  )
}
