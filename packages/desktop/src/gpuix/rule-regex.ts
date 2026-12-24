import type { createPCRE2, PCRE2Regex } from 'pcre2-wasm'

import { t } from '../i18n'

type Pcre2Module = typeof import('pcre2-wasm')

interface Runtime {
  engine: Awaited<ReturnType<typeof createPCRE2>>
  flags: Pcre2Module['FLAGS']
  matchError: Pcre2Module['PCRE2MatchError']
  cache: Map<string, PCRE2Regex>
}

// One engine survives hot reloads. Handles are resolved on use so LRU eviction never
// invalidates a compiled filter retained by a chat pane.
declare global {
  var __chatPcre2: Promise<Runtime> | undefined
}
async function createRuntime(): Promise<Runtime> {
  const mod = await import('pcre2-wasm')
  return {
    engine: await mod.createPCRE2(),
    flags: mod.FLAGS,
    matchError: mod.PCRE2MatchError,
    cache: new Map<string, PCRE2Regex>(),
  }
}
function getRuntime(): Promise<Runtime> {
  return (globalThis.__chatPcre2 ??= createRuntime())
}
const LIMITS = '(*LIMIT_MATCH=10000)(*LIMIT_DEPTH=100)(*LIMIT_HEAP=512)'
function options(subject: string) {
  // PCRE2 restarts its counter at each unanchored starting position. Scale the
  // per-start allowance down for long subjects to bound total interpreter work.
  return {
    matchLimit: Math.max(100, Math.min(10000, Math.floor(100000 / Math.max(1, subject.length)))),
    depthLimit: 100,
  }
}

export interface TextMatcher {
  test(subject: string): boolean
  exec(subject: string): (string | undefined)[] | null
  matchAll(subject: string): { index: number; text: string }[]
}

export class RuleRegex implements TextMatcher {
  private constructor(
    readonly source: string,
    readonly insensitive: boolean,
    private readonly runtime: Runtime,
  ) {}

  static async create(source: string, insensitive = false): Promise<RuleRegex> {
    if (source.length > 512) throw new Error(t('commands.rule.regexTooLong'))
    const runtime = await getRuntime()
    const regex = new RuleRegex(source, insensitive, runtime)
    regex.handle()
    return regex
  }

  private handle(): PCRE2Regex {
    const key = `${this.insensitive ? 'i' : ''}:${this.source}`
    const { cache, engine, flags } = this.runtime
    let handle = cache.get(key)
    if (handle) cache.delete(key)
    else {
      handle = engine.compile(
        LIMITS + this.source,
        flags.UCP | (this.insensitive ? flags.CASELESS : 0),
      )
    }
    cache.set(key, handle)
    if (cache.size > 128) {
      const oldest = cache.keys().next().value!
      cache.get(oldest)!.destroy()
      cache.delete(oldest)
    }
    return handle
  }

  exec(subject: string): (string | undefined)[] | null {
    try {
      const match = this.handle().match(subject.slice(0, 8192), options(subject))
      return match ? [match.match, ...match.groups.map((value) => value ?? undefined)] : null
    } catch (error) {
      if (error instanceof this.runtime.matchError) return null
      throw error
    }
  }

  test(subject: string): boolean {
    return this.exec(subject) !== null
  }

  matchAll(subject: string): { index: number; text: string }[] {
    const matches: { index: number; text: string }[] = []
    try {
      for (const match of this.handle().matchAllIterator(
        subject.slice(0, 8192),
        options(subject),
      )) {
        if (matches.length === 256) return []
        matches.push({ index: match.index, text: match.match })
      }
      return matches
    } catch (error) {
      // Never apply a partial replacement when the engine exhausts its budget.
      if (error instanceof this.runtime.matchError) return []
      throw error
    }
  }
}

export async function compileRuleRegex(pattern: string, insensitive: boolean): Promise<RuleRegex> {
  return RuleRegex.create(pattern, insensitive)
}

export class PlainTextMatcher implements TextMatcher {
  private readonly needle: string
  private readonly wholeWord: boolean
  private readonly boundary: RegExp | null

  constructor(
    pattern: string,
    private readonly insensitive: boolean,
    wholeWord: boolean,
  ) {
    this.needle = insensitive ? pattern.toLowerCase() : pattern
    this.wholeWord = wholeWord
    this.boundary = wholeWord ? /[\p{L}\p{N}_]/u : null
  }

  private haystack(subject: string): string {
    const text = subject.slice(0, 8192)
    return this.insensitive ? text.toLowerCase() : text
  }

  private isWholeWord(text: string, start: number, end: number): boolean {
    if (!this.boundary) return true
    const before = start > 0 ? text[start - 1]! : ''
    const after = end < text.length ? text[end]! : ''
    return !this.boundary.test(before) && !this.boundary.test(after)
  }

  test(subject: string): boolean {
    if (!this.needle) return false
    const text = this.haystack(subject)
    let from = 0
    while (from <= text.length - this.needle.length) {
      const index = text.indexOf(this.needle, from)
      if (index < 0) return false
      const end = index + this.needle.length
      if (this.isWholeWord(subject.slice(0, 8192), index, end)) return true
      from = index + 1
    }
    return false
  }

  exec(subject: string): (string | undefined)[] | null {
    if (!this.needle) return null
    const source = subject.slice(0, 8192)
    const text = this.insensitive ? source.toLowerCase() : source
    let from = 0
    while (from <= text.length - this.needle.length) {
      const index = text.indexOf(this.needle, from)
      if (index < 0) return null
      const end = index + this.needle.length
      if (this.isWholeWord(source, index, end)) return [source.slice(index, end)]
      from = index + 1
    }
    return null
  }

  matchAll(subject: string): { index: number; text: string }[] {
    if (!this.needle) return []
    const source = subject.slice(0, 8192)
    const text = this.insensitive ? source.toLowerCase() : source
    const matches: { index: number; text: string }[] = []
    let from = 0
    while (from <= text.length - this.needle.length) {
      const index = text.indexOf(this.needle, from)
      if (index < 0) break
      const end = index + this.needle.length
      if (this.isWholeWord(source, index, end)) {
        if (matches.length === 256) return []
        matches.push({ index, text: source.slice(index, end) })
        from = end || index + 1
      } else from = index + 1
    }
    return matches
  }
}

export function compilePlainTextMatcher(
  pattern: string,
  insensitive: boolean,
  wholeWord: boolean,
): PlainTextMatcher {
  return new PlainTextMatcher(pattern, insensitive, wholeWord)
}
