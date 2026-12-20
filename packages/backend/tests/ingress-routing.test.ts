import { describe, expect, test } from 'bun:test'
import { resolve } from 'node:path'

import { DESKTOP_WEBSOCKET_PATH } from '@twirchat/shared/protocol'

import { createTwitchHistoryService } from '../src/api/twitch-history.ts'
import { accountRoutes } from '../src/routes/accounts.ts'
import { authRoutes } from '../src/routes/auth.ts'
import { chatToolsRoutes } from '../src/routes/chat-tools.ts'
import { createDonationOAuthRoutes } from '../src/routes/donations.ts'
import { emoteCatalogRoutes } from '../src/routes/emote-catalog.ts'
import { moderationRoutes } from '../src/routes/moderation.ts'
import { providerProxyRoutes } from '../src/routes/provider-proxy.ts'
import { streamRoutes } from '../src/routes/stream.ts'
import { createTwitchHistoryRoutes } from '../src/routes/twitch-history.ts'
import { userCardRoutes } from '../src/routes/user-card.ts'
import { userProfileRoutes } from '../src/routes/user-profile.ts'
import { webhookRoutes } from '../src/routes/webhooks.ts'
import { youtubeRoutes } from '../src/routes/youtube.ts'

interface TraefikRule {
  match: string
  service: string
}

const ingressPath = resolve(import.meta.dir, '../../../deploy/kubernetes/ingress.yaml')

function parseBackendMatchers(yaml: string): Map<string, TraefikRule[]> {
  const routesByIngress = new Map<string, TraefikRule[]>()
  for (const doc of yaml.split(/^---$/mu)) {
    if (!/kind:\s*IngressRoute\b/u.test(doc)) continue
    const nameMatch = /metadata:\s*\n\s+name:\s*(\S+)/u.exec(doc)
    if (!nameMatch?.[1]) continue
    const rules: TraefikRule[] = []
    const rulePattern = /match:\s*'([^']+)'[\s\S]*?services:\s*\n\s*-\s*name:\s*(\S+)/gu
    for (const match of doc.matchAll(rulePattern)) {
      if (match[1] && match[2]) {
        rules.push({ match: match[1], service: match[2] })
      }
    }
    routesByIngress.set(nameMatch[1], rules)
  }
  return routesByIngress
}

function matchesTraefikPathRule(rule: string, pathname: string): boolean {
  const exactPaths = [...rule.matchAll(/Path\(`([^`]+)`\)/gu)].map((m) => m[1] ?? '')
  const prefixes = [...rule.matchAll(/PathPrefix\(`([^`]+)`\)/gu)].map((m) => m[1] ?? '')
  return (
    exactPaths.some((exact) => pathname === exact) ||
    prefixes.some((prefix) => pathname.startsWith(prefix))
  )
}

function collectBackendRoutes(): string[] {
  const twitchHistoryRoutes = createTwitchHistoryRoutes(
    createTwitchHistoryService({ providers: [] }),
  )
  const routeTables: Record<string, unknown>[] = [
    authRoutes,
    createDonationOAuthRoutes(undefined),
    accountRoutes,
    streamRoutes,
    moderationRoutes,
    userCardRoutes,
    userProfileRoutes,
    chatToolsRoutes,
    emoteCatalogRoutes,
    providerProxyRoutes,
    twitchHistoryRoutes,
    webhookRoutes,
    youtubeRoutes,
  ]
  const paths = routeTables.flatMap((table) => Object.keys(table))
  paths.push('/health', DESKTOP_WEBSOCKET_PATH, '/proxy/7tv/01F6M321000000000000000000')
  return paths
}

describe('Traefik ingress routing split', () => {
  test('routes every backend endpoint to twirchat-backend on HTTP and HTTPS', async () => {
    const yaml = await Bun.file(ingressPath).text()
    const routesByIngress = parseBackendMatchers(yaml)
    expect([...routesByIngress.keys()].toSorted()).toEqual(['twirchat-http', 'twirchat-https'])

    const backendPaths = collectBackendRoutes()
    expect(backendPaths.length).toBeGreaterThan(20)

    for (const [ingressName, rules] of routesByIngress) {
      const backendRules = rules.filter((r) => r.service === 'twirchat-backend')
      expect(backendRules.length).toBeGreaterThanOrEqual(2)

      for (const routePath of backendPaths) {
        const concretePath = routePath.replace(/:[^/]+/gu, 'example')
        const routedToBackend = backendRules.some((r) =>
          matchesTraefikPathRule(r.match, concretePath),
        )
        expect(
          routedToBackend,
          `${ingressName} must route ${concretePath} to twirchat-backend`,
        ).toBe(true)
      }
    }
  })

  test('falls through landing and non-backend lookalike paths to twirchat-landing', async () => {
    const yaml = await Bun.file(ingressPath).text()
    const routesByIngress = parseBackendMatchers(yaml)
    const landingPaths = [
      '/',
      '/_nuxt/entry.CJCVOqkn.css',
      '/_payload.json',
      '/images/twirchat-icon.svg',
      '/apis',
      '/authentication',
      '/healthcheck',
      '/ws-docs',
      '/proxies',
      '/webhooks-guide',
    ]

    for (const [ingressName, rules] of routesByIngress) {
      const backendRules = rules.filter((r) => r.service === 'twirchat-backend')
      const fallbackRule = rules.find((r) => r.service === 'twirchat-landing')
      expect(
        fallbackRule,
        `${ingressName} must have a twirchat-landing fallback route`,
      ).toBeDefined()

      for (const landingPath of landingPaths) {
        const routedToBackend = backendRules.some((r) =>
          matchesTraefikPathRule(r.match, landingPath),
        )
        expect(
          routedToBackend,
          `${ingressName} must not capture landing path ${landingPath} as backend`,
        ).toBe(false)
      }
    }
  })
})
