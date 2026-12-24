import { Check, ChevronDown, Minus, X } from 'lucide-react'
import { useState } from 'react'

import { TwirLogo } from '@/components/brand/TwirLogo'
import { SectionHeader } from '@/components/ui/section-headers/SectionHeader'

import { COMPARISON_CLIENTS, COMPARISON_ROWS } from './consts'
import type { ComparisonCell, ComparisonClient, ComparisonRow } from './types'

function getCell(row: ComparisonRow, clientId: ComparisonClient['id']): ComparisonCell {
  return row[clientId]
}

function getTooltip(cell: ComparisonCell): string {
  if (cell.label) return cell.label
  if (cell.status === 'yes') return 'Supported'
  if (cell.status === 'partial') return 'Partial support'
  return 'Not supported'
}

export function ComparisonSection() {
  const [expanded, setExpanded] = useState(false)

  return (
    <section id="compare" className="relative overflow-hidden py-20 lg:py-28">
      <div className="pointer-events-none absolute top-10 left-8 h-16 w-16 lg:top-14 lg:left-14">
        <span className="section-wave section-wave-4" />
        <span className="section-wave section-wave-3" />
        <span className="section-wave section-wave-2" />
        <span className="section-wave section-wave-1" />
      </div>
      <div className="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
        <SectionHeader
          title="Comparison"
          description="Comparison with other popular clients."
          align="center"
        />

        <div className="reveal-item reveal-d3 relative mt-12">
          <div className="pointer-events-none absolute -inset-6 rounded-[2rem] bg-[radial-gradient(ellipse_at_center,rgba(139,92,246,0.12),transparent_70%)] blur-2xl" />
          <div
            className={`overflow-hidden rounded-2xl border border-white/10 bg-surface shadow-[0_24px_70px_-28px_rgba(0,0,0,0.85)] transition-[max-height] duration-800 ease-out ${
              expanded ? 'max-h-[2200px]' : 'max-h-[440px]'
            }`}
          >
            <div className="overflow-x-auto">
              <table className="w-full min-w-[680px] border-collapse text-left">
                <thead>
                  <tr className="border-b border-white/10">
                    <th
                      scope="col"
                      className="w-[44%] px-5 py-4 text-xs font-semibold tracking-wider text-ink-muted uppercase"
                    >
                      Feature
                    </th>
                    {COMPARISON_CLIENTS.map((client) => (
                      <th
                        key={client.id}
                        scope="col"
                        className={`w-[14%] px-4 py-4 text-center align-middle ${
                          client.highlighted
                            ? 'border-x border-brand/30 bg-brand/10'
                            : 'border-l border-white/6'
                        }`}
                      >
                        <div className="flex flex-col items-center gap-1">
                          <div className="flex items-center gap-1.5">
                            {client.highlighted ? <TwirLogo sizeClass="h-4 w-4" /> : null}
                            <span
                              className={`text-sm font-semibold ${
                                client.highlighted ? 'text-white' : 'text-ink-secondary'
                              }`}
                            >
                              {client.name}
                            </span>
                          </div>
                          <span className="font-mono text-[10px] font-normal whitespace-nowrap text-ink-subtle">
                            {client.subtitle}
                          </span>
                        </div>
                      </th>
                    ))}
                  </tr>
                </thead>

                <tbody className="divide-y divide-white/6 text-xs">
                  {COMPARISON_ROWS.map((row, rowIndex) => (
                    <tr
                      key={row.title}
                      className="group/row transition-colors hover:bg-brand/[0.07]"
                    >
                      <th
                        scope="row"
                        className="px-5 py-3.5 text-left transition-colors group-hover/row:border-brand/20 group-hover/row:bg-brand/[0.07]"
                      >
                        <div className="text-[13px] font-semibold text-white">{row.title}</div>
                        <div className="mt-0.5 text-[11px] font-normal text-ink-muted">
                          {row.description}
                        </div>
                      </th>

                      {COMPARISON_CLIENTS.map((client, clientIndex) => {
                        const cell = getCell(row, client.id)
                        const tooltip = getTooltip(cell)
                        return (
                          <td
                            key={client.id}
                            className={`px-4 py-3.5 text-center transition-colors group-hover/row:border-brand/20 ${
                              client.highlighted
                                ? 'border-x border-brand/30 bg-brand/[0.06] group-hover/row:bg-brand/[0.12]'
                                : 'border-l border-white/6 group-hover/row:bg-brand/[0.07]'
                            }`}
                          >
                            <div className="group relative inline-flex items-center justify-center">
                              {cell.status === 'yes' ? (
                                <span
                                  tabIndex={0}
                                  aria-label={tooltip}
                                  className="inline-flex h-6 w-6 cursor-default items-center justify-center rounded-full border border-success/35 bg-success/20 text-success transition-transform group-hover:scale-110"
                                >
                                  <Check className="h-3.5 w-3.5" />
                                </span>
                              ) : cell.status === 'partial' ? (
                                <span
                                  tabIndex={0}
                                  aria-label={tooltip}
                                  className="inline-flex h-6 w-6 cursor-default items-center justify-center rounded-full border border-amber-400/30 bg-amber-400/15 text-amber-400 transition-transform group-hover:scale-110"
                                >
                                  <Minus className="h-3.5 w-3.5" />
                                </span>
                              ) : (
                                <span
                                  tabIndex={0}
                                  aria-label={tooltip}
                                  className="inline-flex h-6 w-6 cursor-default items-center justify-center rounded-full border border-white/8 bg-white/[0.04] text-ink-subtle/70 transition-transform group-hover:scale-110"
                                >
                                  <X className="h-3 w-3" />
                                </span>
                              )}

                              <span
                                role="tooltip"
                                className={`pointer-events-none invisible absolute z-20 rounded-lg border border-white/12 bg-[#141319] px-2.5 py-1 text-[11px] font-medium whitespace-nowrap text-white opacity-0 shadow-lg transition-opacity duration-150 group-focus-within:visible group-focus-within:opacity-100 group-hover:visible group-hover:opacity-100 ${
                                  clientIndex === COMPARISON_CLIENTS.length - 1
                                    ? 'right-0'
                                    : 'left-1/2 -translate-x-1/2'
                                } ${rowIndex === 0 ? 'top-full mt-2' : 'bottom-full mb-2'}`}
                              >
                                {tooltip}
                              </span>
                            </div>
                          </td>
                        )
                      })}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>

          {!expanded ? (
            <div className="absolute inset-x-0 bottom-0">
              <div className="pointer-events-none h-40 rounded-b-2xl bg-gradient-to-t from-canvas via-canvas/85 to-transparent backdrop-blur-[1.5px]" />
              <div className="absolute inset-x-0 bottom-5 flex justify-center">
                <button
                  type="button"
                  aria-label="Show full comparison"
                  className="inline-flex h-11 w-11 cursor-pointer items-center justify-center rounded-full border border-white/10 bg-surface/90 text-white shadow-lg backdrop-blur-sm transition hover:bg-white/10"
                  onClick={() => setExpanded(true)}
                >
                  <ChevronDown className="h-5 w-5" />
                </button>
              </div>
            </div>
          ) : null}
        </div>
      </div>
    </section>
  )
}
