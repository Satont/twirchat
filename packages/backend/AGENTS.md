# TwirChat Backend

The hosted Bun service provides HTTP and WebSocket endpoints backed by PostgreSQL. Start with the [architecture map](../../docs/architecture.md) for its responsibilities and the [backend README](README.md#local-development) for local setup and deployment.

## Where to work

| Task                                   | Entry point                                                                                                                                                                        |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Change HTTP routes or server lifecycle | [Server composition](src/index.ts) and [route handlers](src/routes)                                                                                                                |
| Change desktop WebSocket behavior      | [Handlers](src/ws/handlers.ts), [ingress schema](src/ws/message-schema.ts), [connection registry](src/ws/connection-manager.ts), and [shared wire contract](../shared/protocol.ts) |
| Change persisted hosted data           | [PostgreSQL stores](src/db/store.ts) and [startup migrations](src/db/migrations.ts)                                                                                                |
| Change provider requests or caches     | [Provider API modules](src/api), [application grants](src/api/app-credentials.ts), [7TV client](src/seventv/client.ts), and [YouTube relay](src/youtube)                           |
| Change OAuth or Kick webhooks          | [Kick OAuth routes](src/routes/auth.ts), [donation OAuth routes](src/routes/donations.ts), and [Kick webhook ingress](src/routes/webhooks.ts)                                      |
| Change environment configuration       | [Startup schema](src/config.ts) and [local template](.env.example)                                                                                                                 |

## Hosted boundaries

- Use parameterized `Bun.sql` tagged templates for PostgreSQL. Validate external payloads at ingress; use structured errors and logs without full credentials. Follow the [root TypeScript rules](../../AGENTS.md#typescript-and-react-quality) instead of suppressing type errors.
- Desktop client identity is not provider OAuth. Use the [shared protocol](../shared/protocol.ts) for wire names. The [WebSocket upgrade](src/index.ts) requires a client secret, while HTTP checks are route-specific; inspect the route rather than assuming global authentication. Client registration is persisted in PostgreSQL.
- Never bypass [Kick webhook signature verification](src/auth/kick-webhook.ts); reject invalid HMAC-SHA256 signatures before processing events. The [startup schema](src/config.ts) requires `KICK_WEBHOOK_SECRET`.
- Hosted Kick and MemeAlerts use the [shared PKCE primitives](../shared/pkce.ts). Twitch and YouTube user authorization stays in the desktop. Check [compatibility decisions](../../docs/architecture-progress.md#awaiting-a-product-or-compatibility-decision) before removing legacy endpoints or persisted formats.

## Development and verification

The [manifest](package.json) defines `dev`, `start`, `build:prod`, `typecheck`, and `test`. Run `bun run typecheck` and `bun run test` from this package, or use the root workspace gates in [AGENTS.md](../../AGENTS.md). Use the backend test script so file isolation keeps provider mocks and caches from leaking between suites.
