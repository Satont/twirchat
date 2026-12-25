import { dirname, isAbsolute, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const workspaceRoot = fileURLToPath(new URL('../', import.meta.url))
const workspaceName = /^(?:backend|shared)$/u
const workspaceImport = /^@twirchat\/(backend|shared)(?:[/\\]|$)/u

function workspacePackage(filename) {
  const [directory, name] = relative(workspaceRoot, filename).split(sep)
  return directory === 'packages' && workspaceName.test(name ?? '') ? name : undefined
}

function workspaceRelativePath(filename) {
  return relative(workspaceRoot, filename).split(sep).join('/')
}

function workspaceLink(path) {
  if (path.startsWith('../')) return undefined
  return /(?:^|\/)node_modules\/@twirchat\/(backend|shared)(?:\/|$)/u.exec(path)
}

function importSpecifier(node) {
  if (node?.type === 'Literal' && typeof node.value === 'string') return node.value
  if (node?.type === 'TemplateLiteral' && node.expressions.length === 0)
    return node.quasis[0]?.value.cooked ?? undefined
  return undefined
}

function importSource(node) {
  if (node.type === 'CallExpression') return node.arguments[0]
  if (node.type === 'TSImportEqualsDeclaration') {
    if (node.moduleReference.type === 'TSExternalModuleReference')
      return node.moduleReference.expression
    return undefined
  }
  return node.source
}

function importedFile(filename, specifier) {
  const path = specifier.replaceAll('\\', '/')
  if (isAbsolute(path) || /^\.{1,2}(?:\/|$)/u.test(path)) return resolve(dirname(filename), path)
  if (specifier.startsWith('file:')) {
    try {
      return fileURLToPath(specifier)
    } catch {
      return undefined
    }
  }
  return undefined
}

function packageForAlias(specifier) {
  const packageName = workspaceImport.exec(specifier)?.[1]
  if (packageName) return packageName
  if (/^@backend(?:[/\\]|$)/u.test(specifier)) return 'backend'
  return undefined
}

/** @type {Parameters<import('oxlint/plugins-dev').RuleTester['run']>[1]} */
const workspaceImportBoundaries = {
  meta: {
    type: 'problem',
    schema: [],
    messages: {
      direction: '{{from}} cannot import {{target}}. Put cross-app contracts in @twirchat/shared.',
      sharedEntry: 'Import shared code through @twirchat/shared rather than its filesystem path.',
      aliasPath: 'Use a canonical workspace import without dot segments or backslashes.',
    },
  },
  create(context) {
    const from = workspacePackage(context.filename)
    if (!from) return {}

    return {
      'ImportDeclaration, ExportNamedDeclaration[source], ExportAllDeclaration, ImportExpression, TSImportType, TSImportEqualsDeclaration, CallExpression[callee.name="require"]'(
        node,
      ) {
        const source = importSource(node)
        const rawSpecifier = importSpecifier(source)
        if (rawSpecifier === undefined) return
        const specifier = rawSpecifier.split(/[?#]/u, 1)[0]
        const alias = packageForAlias(specifier)
        if (alias && /\\|(?:^|\/)\.{1,2}(?:\/|$)/u.test(specifier)) {
          context.report({ node: source, messageId: 'aliasPath' })
          return
        }
        const file = alias ? undefined : importedFile(context.filename, specifier)
        const filePath = file ? workspaceRelativePath(file) : undefined
        const link = filePath ? workspaceLink(filePath) : undefined
        const target = alias ?? link?.[1] ?? (file ? workspacePackage(file) : undefined)
        if (!target || target === from) return
        if (target !== 'shared') {
          context.report({ node: source, messageId: 'direction', data: { from, target } })
        } else if (file) {
          context.report({ node: source, messageId: 'sharedEntry' })
        }
      },
    }
  },
}

/** @type {Parameters<import('oxlint/plugins-dev').RuleTester['run']>[1]} */
const noTypeAssertions = {
  meta: {
    type: 'problem',
    schema: [],
    messages: {
      assertion: 'Validate external data and narrow its type instead of using a type assertion.',
    },
  },
  create(context) {
    return {
      TSAsExpression(node) {
        context.report({ node, messageId: 'assertion' })
      },
      TSTypeAssertion(node) {
        context.report({ node, messageId: 'assertion' })
      },
    }
  },
}

/** @type {Parameters<import('oxlint/plugins-dev').RuleTester['run']>[1]} */
const noLocalTypeDeclarations = {
  meta: {
    type: 'problem',
    schema: [],
    messages: { localType: 'Declare named interfaces and type aliases at module scope.' },
  },
  create(context) {
    return {
      'TSInterfaceDeclaration, TSTypeAliasDeclaration'(node) {
        if (
          context.sourceCode
            .getAncestors(node)
            .some(
              (ancestor) =>
                'type' in ancestor &&
                (ancestor.type === 'FunctionDeclaration' ||
                  ancestor.type === 'FunctionExpression' ||
                  ancestor.type === 'ArrowFunctionExpression'),
            )
        )
          context.report({ node, messageId: 'localType' })
      },
    }
  },
}

const kickPublicEndpoint = /^https:\/\/api\.kick\.com\/public(?=$|[/?#])/iu
const kickOriginPrefix = /^https:\/\/api\.kick\.com\/?$/iu
const twitchHelixEndpoint = /^https:\/\/api\.twitch\.tv\/helix(?=$|[/?#])/iu
const sharedProviderEndpoint =
  /^https:\/\/(?:id\.kick\.com\/oauth\/(?:authorize|token)|id\.twitch\.tv\/oauth2\/(?:token|device|validate)|gql\.twitch\.tv\/gql|7tv\.io\/v4\/gql)(?=$|[?#])/iu

function isInlineProviderEndpoint(value) {
  return (
    kickPublicEndpoint.test(value) ||
    twitchHelixEndpoint.test(value) ||
    sharedProviderEndpoint.test(value)
  )
}

/** @type {Parameters<import('oxlint/plugins-dev').RuleTester['run']>[1]} */
const noInlineProviderEndpoints = {
  meta: {
    type: 'problem',
    schema: [],
    messages: {
      endpoint: 'Use the canonical provider endpoint from @twirchat/shared/constants.',
    },
  },
  create(context) {
    const path = workspaceRelativePath(context.filename)
    if (
      !/^packages\/(?:backend\/src|shared)\//u.test(path) ||
      path === 'packages/shared/constants.ts' ||
      /(?:^|\/)(?:tests?|__tests__|__fixtures__)\/|\.(?:test|spec)\.[^/]+$/u.test(path)
    )
      return {}

    return {
      Literal(node) {
        if (typeof node.value === 'string' && isInlineProviderEndpoint(node.value))
          context.report({ node, messageId: 'endpoint' })
      },
      TemplateLiteral(node) {
        const prefix = node.quasis[0]?.value.cooked
        if (
          prefix &&
          (isInlineProviderEndpoint(prefix) ||
            (node.expressions.length > 0 && kickOriginPrefix.test(prefix)))
        )
          context.report({ node, messageId: 'endpoint' })
      },
    }
  },
}

export default {
  meta: { name: 'project-quality' },
  rules: {
    'workspace-import-boundaries': workspaceImportBoundaries,
    'no-type-assertions': noTypeAssertions,
    'no-local-type-declarations': noLocalTypeDeclarations,
    'no-inline-provider-endpoints': noInlineProviderEndpoints,
  },
}
