# TwirChat architecture

TwirChat is a native desktop client for viewers, streamers, and moderators. It reads and sends chat across Twitch, YouTube, Kick, VK Play Live, and installed plugin transports. Workspaces, moderation, donations, OBS control, and the OBS browser overlay are built into the native Rust CPUI runtime (`packages/desktop-cpui`). The hosted backend supports provider operations that need a public endpoint, confidential credentials, or a connection shared across clients. It does not render the desktop or own its workspaces.

## Dependency and runtime map

```mermaid
graph LR
    CPUI[Rust CPUI desktop views] --> Runtime[Desktop Tokio runtime]
    Runtime --> Local[(Desktop SQLite and profile files)]
    Runtime --> Providers[Provider APIs and transports]
    Runtime --> Hosted[Hosted Bun HTTP and WebSocket]
    Hosted --> Providers
    Hosted --> PG[(PostgreSQL)]
    Runtime --> OverlayServer[Local OBS HTTP and WebSocket]
    OBS[Browser overlay in OBS] --> OverlayServer
    Runtime --> Plugin[Plugin subprocess]
    Plugin --> Providers
    Hosted --> Shared[Shared TypeScript contracts and utilities]
    Landing[Astro landing page] --> Shared
```

Arrows show calls, protocol dependencies, or imports, not the direction of every event. TypeScript workspace packages (`packages/backend`, `packages/landing`) import shared code through `@twirchat/shared` exports, not filesystem paths. `packages/shared` does not import backend code. Oxlint checks this direction for literal JS/TS import specifiers, including type imports, re-exports, and dynamic imports. The repository-wide `import/no-cycle` check also counts type dependencies. Repository-level tests and plugin examples are outside the workspace rule. Plugins are separate processes, not a security sandbox.

| Area                                      | Entry or public seam                                                                                                                                                                                                                             | Owns                                                                                                                                                                                              |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Native desktop and lifecycle              | [`desktop-cpui/src/main.rs`](../packages/desktop-cpui/src/main.rs), [`desktop-cpui/src/runtime.rs`](../packages/desktop-cpui/src/runtime.rs)                                                                                                     | Native CPUI windows, `softbuffer` CPU rendering, Tokio async runtime composition, Velopack updater hooks, and graceful shutdown.                                                                  |
| Desktop UI and design system              | [`desktop-cpui/src/ui`](../packages/desktop-cpui/src/ui), [`desktop-cpui/src/theme`](../packages/desktop-cpui/src/theme), [`desktop-cpui/src/i18n`](../packages/desktop-cpui/src/i18n), [`desktop-cpui/assets`](../packages/desktop-cpui/assets) | CPUI primitives, 42 theme presets and custom palettes, localized presentation, embedded fonts/icons/brand marks, and keyboard/pointer interactions.                                               |
| Desktop durable state                     | [`desktop-cpui/src/store`](../packages/desktop-cpui/src/store), [`desktop-cpui/src/model`](../packages/desktop-cpui/src/model)                                                                                                                   | SQLite accounts, encrypted credentials, settings, layouts, and local chat history; profile files for runtime assets and installed plugins.                                                        |
| Desktop chat and cosmetics                | [`desktop-cpui/src/platforms`](../packages/desktop-cpui/src/platforms), [`desktop-cpui/src/cosmetics`](../packages/desktop-cpui/src/cosmetics), [`desktop-cpui/src/domain`](../packages/desktop-cpui/src/domain)                                 | Provider connections (Twitch, YouTube, Kick, VK Play Live), normalization, 7TV/BTTV/FFZ emote & badge resolution, filtering, highlights, and deduplication.                                       |
| Desktop identity, integrations, & overlay | [`desktop-cpui/src/net`](../packages/desktop-cpui/src/net), [`desktop-cpui/src/integrations`](../packages/desktop-cpui/src/integrations), [`plugins/api.ts`](../plugins/api.ts)                                                                  | Desktop OAuth callbacks, authenticated backend HTTP/WebSocket access, donations, OBS Remote, local OBS overlay HTTP/WS server, and plugin host lifecycle (`plugins/streamx` is a tracked plugin). |
| Hosted HTTP, WebSocket, and configuration | [`backend/src/index.ts`](../packages/backend/src/index.ts), [`routes`](../packages/backend/src/routes), [`ws`](../packages/backend/src/ws), [`config.ts`](../packages/backend/src/config.ts)                                                     | HTTP routing, startup/shutdown, request validation, ephemeral client connections and subscription/fan-out state. Config is parsed at startup.                                                     |
| Hosted persistence and providers          | [`db/store.ts`](../packages/backend/src/db/store.ts), [`db/migrations.ts`](../packages/backend/src/db/migrations.ts), [`api`](../packages/backend/src/api), [`auth`](../packages/backend/src/auth), [`youtube`](../packages/backend/src/youtube) | PostgreSQL client/account records and legacy Kick sessions; upstream provider calls, webhooks, metadata and cache policy, history and anonymous YouTube relay.                                    |
| Shared contracts                          | [`shared/types.ts`](../packages/shared/types.ts), [`shared/protocol.ts`](../packages/shared/protocol.ts), [`shared/youtube`](../packages/shared/youtube)                                                                                         | Normalized chat and settings types, validated desktop↔hosted wire messages, schema/codegen and shared gRPC session logic. Feature contracts use explicit subpath imports.                         |
| Marketing landing page                    | [`packages/landing`](../packages/landing)                                                                                                                                                                                                        | Static Astro site with interactive React preview islands and self-contained theme/icon primitives under `src/lib/gpuix-web/`.                                                                     |

## Constraints and historical decisions

- **Native Rust CPUI runtime:** `packages/desktop-cpui` replaced the legacy Bun/GPUIX client across all release targets (Linux x64, Windows x64, macOS arm64/x64), rendering on the CPU through `softbuffer` without requiring a GPU or Vulkan driver.
- **Persisted vs. on-wire compatibility:** The SQLite profile (`~/.twirchat/db.sqlite`) and PostgreSQL account migrations remain backward-compatible with older data; hosted endpoints can have older desktop callers. Audit real callers before removing routes, fields, migrations, or preference translations.
- **Validation:** Root `bun run check` runs quality-rule fixtures, local documentation link checks, typechecks, lint, and format. `bun run test` runs workspace and QA helper suites. Rust quality gates run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --locked` on `packages/desktop-cpui`. [CI validation](../.github/workflows/validation.yml) adds codegen, release assets, deployment configuration and isolated PostgreSQL coverage. [Desktop builds](../.github/workflows/desktop-build.yml) include `--twirchat-release-smoke` across all four targets and an isolated AppImage GUI smoke test on Linux. See the [release guide](releasing.md).

See the [refactoring log and backlog](architecture-progress.md) for historical decisions and notes.
