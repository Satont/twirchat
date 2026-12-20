import {
  createProviderRelay,
  ProviderRelayError,
  providerRelay,
  readRelayBody,
} from '../api/provider-relay'
import { json, requireClient } from './utils'

type Relay = ReturnType<typeof createProviderRelay>
type Authorize = (request: Request) => Promise<{ clientSecret: string } | Response>

function acceptsGzipEncoding(header: string | null): boolean {
  if (!header) return false
  for (const part of header.split(',')) {
    const [rawEncoding, ...params] = part.trim().split(';')
    const encoding = rawEncoding?.trim().toLowerCase()
    if (encoding !== 'gzip' && encoding !== 'x-gzip') continue
    let quality = 1
    for (const param of params) {
      const [key, value] = param.split('=')
      if (key?.trim().toLowerCase() === 'q' && value !== undefined) {
        const parsed = Number(value.trim())
        quality = Number.isFinite(parsed) ? parsed : 0
      }
    }
    if (quality > 0) return true
  }
  return false
}

function failure(error: unknown): Response {
  return error instanceof ProviderRelayError
    ? json({ error: error.message }, error.status)
    : json({ error: 'Provider request failed.' }, 502)
}

export function createProviderProxyRoutes(
  service: Relay = providerRelay,
  authorize: Authorize = requireClient,
) {
  const metadata = async (request: Request): Promise<Response> => {
    const client = await authorize(request)
    if (client instanceof Response) return client
    try {
      const source = new URL(request.url).searchParams.get('url') ?? ''
      let body: unknown
      if (request.method === 'POST') {
        const bytes = await readRelayBody(request, 8192)
        try {
          body = JSON.parse(new TextDecoder().decode(bytes))
        } catch {
          throw new ProviderRelayError('Provider request must be valid JSON.')
        }
      }
      const acceptGzip = acceptsGzipEncoding(request.headers.get('accept-encoding'))
      return await service.metadata(source, body, { acceptGzip })
    } catch (error) {
      return failure(error)
    }
  }
  return {
    '/proxy/provider-image': {
      async GET(request: Request): Promise<Response> {
        try {
          return await service.image(new URL(request.url).searchParams.get('url') ?? '')
        } catch (error) {
          return failure(error)
        }
      },
    },
    '/api/provider-metadata': { GET: metadata, POST: metadata },
  }
}

export const providerProxyRoutes = createProviderProxyRoutes()
