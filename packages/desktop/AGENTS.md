# TwirChat Desktop

The desktop runs GPUIX (React + GPUI) and the local runtime in one Bun process. It is not a browser or webview. The Vue overlay is served locally and rendered by OBS. See the [architecture map](../../docs/architecture.md) for state ownership and the hosted service and plugin boundaries.

## Where to work

| Task                                         | Entry point                                                                                                                                         |
| -------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| Change native UI or interaction              | [GPUIX guide](src/gpuix/README.md) and [components](src/gpuix/components)                                                                           |
| Change the UI/runtime contract               | [DesktopBackend](src/gpuix/backend/contract.ts), [React adapter](src/gpuix/backend-context.ts), [request implementations](src/gpuix/backend/api.ts) |
| Change startup, HMR or shutdown              | [Desktop entry point](src/gpuix/main.tsx) and [runtime composition](src/gpuix/backend/server.ts)                                                    |
| Change persisted desktop data                | [SQLite store](src/store), starting at [database initialization](src/store/db.ts)                                                                   |
| Change provider connections or normalization | [Platform adapters](src/platforms) and [watched channel lifecycle](src/watched-channels)                                                            |
| Change OBS overlay delivery or rendering     | [Local overlay server](src/overlay-server.ts) and [Vue overlay](src/views/overlay)                                                                  |

## Development and verification

Use the [desktop manifest](package.json) for script definitions and the Bun version requirement. Run scripts from this package or with `bun run --cwd packages/desktop <script>` from the root. `bun run dev` builds the pinned native runtime and starts development HMR; `bun run start` builds it and runs the desktop in production mode. Use `bun run typecheck`, `bun run test`, and the root checks in [AGENTS.md](../../AGENTS.md). See the [release guide](../../docs/releasing.md) for packaging and [Windows render QA](../../docs/windows-render-qa.md) for verifying Windows custom titlebar and DirectX rendering.

**Agents must run native GUI tests only through `bun run qa:gui` or `bun run qa:native`.** For example, from this package after `bun run build:native`:

```sh
bun run qa:gui --timeout 30 -- bun src/gpuix/main.tsx
```

By default, the launcher uses a private virtual X11 display inside bwrap. Abort on a failed isolation check. Never launch the renderer directly for agent testing, switch the user's workspaces, alter compositor rules or outputs, or forward host display sockets; `focus: false` and `GPUIX_BACKGROUND=1` do not protect the user's desktop. See the [debug helpers](src/gpuix/README.md#debug-helpers) for isolated fixtures and the [root performance requirements](../../AGENTS.md#desktop-performance-is-an-acceptance-requirement) before changing hot paths.

## Desktop boundaries

- Use the in-process bridge for UI requests and subscriptions. Presentation does not import persistence stores or provider adapters directly; the bridge cannot import local presentation modules, and desktop source outside `src/gpuix` cannot import local GPUIX code, including types. See the [architecture map](../../docs/architecture.md#dependency-and-runtime-map) for enforced directions and exceptions.
- Do not use DOM APIs in GPUIX. Use the bridge for UI persistence and clipboard access. Keep Vue and browser-specific code in the overlay.
- [Store notifications](src/state/create-store.ts) are deferred to a macrotask to avoid native reentrancy. Do not expect a synchronous repaint after `.set()` or call it during render.
- Use [RemoteImage](src/gpuix/components/ui/Images/RemoteImage.tsx) for remote images. Spread [`useTextInputFocusTracking`](src/gpuix/state/focus.ts) on every native text editor to suppress global hotkeys while focused; do not call `trackTextInputFocus` directly.
- YouTube chat uses gRPC, not HTTP polling. Regenerate [YouTube bindings](../shared/youtube/gen) with `bun run gen`; do not edit generated files by hand.
