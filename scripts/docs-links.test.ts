import { test } from 'bun:test'
import { stat } from 'node:fs/promises'
import { isAbsolute, relative, resolve, sep } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const root = resolve(import.meta.dir, '..')
const guides = [
  'AGENTS.md',
  'docs/architecture.md',
  'packages/backend/AGENTS.md',
  'packages/desktop/AGENTS.md',
  'packages/desktop/src/gpuix/README.md',
]

function markdownLinks(markdown: string): Set<string> {
  const links = new Set<string>()
  Bun.markdown.render(markdown, {
    link: (_, { href }) => {
      links.add(href)
      return ''
    },
  })
  return links
}

for (const guide of guides) {
  test(`${guide} links resolve in the checkout`, async () => {
    const source = resolve(root, guide)
    const links = markdownLinks(await Bun.file(source).text())
    const problems = await Promise.all(
      [...links].map(async (href): Promise<string | undefined> => {
        // External and site-root links are not checkout-relative.
        if (/^(?:[a-z][\w+.-]*:|\/)/iu.test(href)) return undefined
        try {
          const destination = new URL(href, pathToFileURL(source))
          const target = fileURLToPath(destination)
          const within = relative(root, target)
          if (isAbsolute(within) || within === '..' || within.startsWith(`..${sep}`))
            return `${href}: outside the repository`
          await stat(target)
          return undefined
        } catch (error) {
          return `${href}: ${String(error)}`
        }
      }),
    )
    const failures = problems.filter(Boolean)
    if (failures.length) throw new Error(failures.join('\n'))
  })
}
