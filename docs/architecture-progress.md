# Architecture refactoring log

The [architecture map](architecture.md) describes the current system. This log records completed changes and separates verified debt from changes that need a decision. Check all callers and preserve external contracts before retiring an implementation.

## Completed

### Round 1 — Own OAuth primitives in `shared`

- **Baseline:** `f18f73b`, Bun 1.4.4, pinned GPUIX build from `native/gpuix/source.json`. `bun run check` passed. `bun run test` passed with 1,729 tests and 27 skips after preparing the native artifact. Two isolated desktop test cases fail in a fresh worktree without that artifact; `bun run --cwd packages/desktop build:native` resolves this prerequisite.
- **Decision:** Move the two identical S256 challenge, verifier, and random-state implementations to `@twirchat/shared/pkce`. Importing one application from the other would invert the workspace dependency. Sharing OAuth sessions would conflate different storage, callback, expiry, and error contracts. Keep session ownership local.
- **Migration:** Hosted Kick and MemeAlerts and desktop Kick, YouTube, VK Play, Twir upload, MemeAlerts, and DonationAlerts now use the shared primitives where applicable. The desktop YouTube session logic remains in `auth/pkce-sessions.ts`; neither application keeps a copy or compatibility re-export of the primitives.
- **Safeguard:** Shared tests pin RFC 7636's S256 vector, verifier format, and random state shape. The desktop OAuth and image uploader tests and hosted donation OAuth tests cover provider-specific flow behavior. Independent review verified all import paths and unchanged crypto and session implementations. No external contract, persisted state, UI, or chat hot path changes.

### Round 2 — Own hosted app credentials outside stream status

- **Decision:** Move client-credentials grants and their caches to `backend/src/api/app-credentials.ts`. Keeping them in stream status makes unrelated features depend on a route implementation. One generic retry/cache client would conflate provider policies: Twitch coalesces grants and retries a Helix 401 once; Kick does neither. Share only the form grant, response parser, and refresh margin.
- **Migration:** Stream status, batch status, category search, Twitch users, badges, emote catalog, profile, and card metadata all use the credentials module. It keeps raw tokens private and owns Kick auth headers; batch status still acquires one set of headers per nonempty batch. The old stream-status exports are gone.
- **Safeguard:** Credential tests characterized the original implementation before extraction and pin coalescing, separate provider caches, the expiry margin, caller options, and the single Helix 401 retry. Backend test files run isolated so provider mocks and module-level caches cannot leak across suites. Independent review confirmed the full caller migration and the unchanged retry, timeout, and wire contracts.

### Round 3 — Enforce workspace import direction

- **Baseline:** The TypeScript and Vue import scan found no desktop↔backend or shared→app dependencies. `chat-layout-store.ts` was the one workspace consumer reaching shared through a filesystem path; it now imports from `@twirchat/shared/types`.
- **Decision:** Extend the existing Oxlint plugin rather than add a graph tool. Built-in import restrictions missed normalized relative paths and TypeScript import types. The rule enforces the audited package direction and shared entry points, not arbitrary dynamic resolution or internal package layering.
- **Safeguard:** `workspace-import-boundaries` is a CI lint error. Pinned CLI fixtures cover aliases, normalized relative paths, type imports, re-exports, literal dynamic imports, `require`, Vue scripts, and existing integration-test exceptions. The fixture runner checks imports from a nested working directory too.

### Round 4 — Keep desktop OAuth callbacks acyclic

- **Decision:** The local callback server owns browser responses; provider handlers own credential validation, exchanges, and account persistence. A separate HTML helper would break the import cycle but leave provider code responsible for the transport. No generic provider callback framework is needed.
- **Migration:** Kick, YouTube, and VK Play Live handlers return sign-in data to the server. The server renders the same success HTML after the existing sign-in completion, and owns VK Play Live's fragment-to-POST page. All three reverse imports are gone; Twitch device sign-in keeps its existing completion path.
- **Safeguard:** The desktop OAuth tests cover the actual request handler, including Kick and YouTube PKCE, VK Play Live's two callback methods, success and error HTML, unknown routes, and account/channel persistence. Oxlint's `import/no-cycle` is enabled for desktop auth; the existing desktop state cycles are not exempted inside that scope.

### Round 5 — Remove type-assisted cycles from desktop feature modules

- **Decision:** Keep the layout and streamer-mode API contracts with their implementing modules and compose them into `DesktopApi`. Move the shared logging settings and paint data shapes into type-only files so neither history nor cosmetics must be imported by the lower-level implementation. Do not move runtime validation, persistence, or rendering for this change.
- **Migration:** Layout and streamer mode no longer depend on the facade. Chat history and the file logger import the same settings type; cosmetics and the renderer import the same paint type. All callers of the moved types now import their owners, without re-exports or changes to method signatures.
- **Safeguard:** Enable Oxlint cycle checks with `ignoreTypes: false` for desktop auth, the in-process backend, and services. The type-inclusive baseline found eight diagnostics there and eight in desktop state; only the latter remain outside the guard. A mixed value/type import fixture fails under the configured rule. Focused tests cover layout persistence, streamer mode, chat logging/history, and paint rendering. Bun emits identical JavaScript for the changed application modules; both new contract files are type-only.

### Round 6 — Break the desktop state dependency cycle

- **Decision:** Give account and layout snapshots independent owners, and keep cold startup orchestration above the state modules. Moving the whole layout controller would expose its write queue and resize reconciliation to other modules. Keep those mechanics in place and move only the tab-close entry that must flush layout before closing.
- **Migration:** `accounts.ts` and `layout-state.ts` keep the existing HMR keys. `initial-data.ts` owns startup and retries. Layout flushes before normal tab close; closing the last pane, already inside the layout queue, calls the tab operation for an already-saved layout. Readers and QA scripts use the new owners directly.
- **Safeguard:** The import audit found no remaining strongly connected components in its resolved TS/Vue graph, including type-only and literal dynamic imports. The type-inclusive Oxlint rule now runs repository-wide. Layout, tab, unread, message-similarity, and history tests cover the preserved operations. The [performance comparison](benchmarks/2026-11-28-state-dependencies/report.md) records the full matrix, repeated production target and HMR QA.

### Round 7 — Enforce the desktop presentation boundary

- **Baseline:** TypeScript resolution found 33 distinct GPUIX imports into desktop `src/store` or `src/platforms`, all in `gpuix/backend`. No production caller needed migration.
- **Decision:** Extend the existing import rule and visitor instead of adding another resolver or an exception list. GPUIX code outside `gpuix/backend` must access stores and adapters through the desktop bridge. Other desktop modules can still call their own persistence and provider dependencies.
- **Safeguard:** CLI fixtures exercise allowed bridge imports and rejected relative paths, aliases, workspace links, file URLs, type imports, re-exports, and literal dynamic imports. The change only affects lint, tests, and documentation.

### Round 8 — Make desktop localization framework-independent

- **Decision:** Keep one translation engine, catalog pair, and active-language store in `desktop/src/i18n`. GPUIX hooks subscribe to that state; providers, plugins, and desktop services need neither React nor the GPUIX module graph to translate.
- **Migration:** Move the existing observable store factory and HMR resource registry into `desktop/src/state`, retaining the macrotask queue and resource keys. GPUIX uses hooks from `gpuix/state/use-store.ts` and `gpuix/hooks/use-translation.ts`; all consumers use the owning modules directly. The English and Russian catalogs are unchanged.
- **Safeguard:** Import lint keeps the two foundation directories independent of GPUIX and React, and allows imports of the translation hook only from presentation within desktop runtime source. Locale tests cover fixed-language translation, retained state, and deferred notifications. The [performance report](benchmarks/2026-11-28-localization/report.md) compares the matched matrix and production target.

### Round 9 — Remove reverse imports into the GPUIX application

- **Baseline:** Three imports from desktop source outside GPUIX pointed into the application, all for types. Those edges pulled 21 GPUIX files into the non-GPUIX TypeScript project despite its `exclude` setting.
- **Decision:** Keep window bounds with the session validator, chatter contracts with the desktop viewer-list feature, and moderation types with the moderation service or existing shared contract. Moving callers into GPUIX would hide the dependency rather than fix ownership. Window bounds and chatter DTO shapes are unchanged.
- **Safeguard:** Oxlint rejects desktop `src` imports into the local GPUIX tree from outside it, including type imports. The rule does not restrict tests, QA harnesses, or the existing direct native dependency of the window scale adapter. The non-GPUIX compilation now includes zero GPUIX application files. The 14 modified existing TypeScript modules emit identical JavaScript, and the new type module emits none; the localization benchmark remains the latest runtime evidence.

### Round 10 — Keep the desktop bridge independent of presentation

- **Baseline:** The bridge had two direct imports into the rest of GPUIX: the history exporter read a text formatter from chat search tools, and the updater read its Linux staging helper. The focused history, search, and updater suites passed 56 tests before migration.
- **Decision:** Keep one transcript formatter shared by clipboard and file export, and place Linux update staging with the desktop services. Moving the entire chat tools module would also move unrelated search and mention behavior. The moved helpers retain their original implementations; the transcript formatter no longer imports the search module or its PCRE2 initialization.
- **Safeguard:** Oxlint rejects imports from the bridge into other local GPUIX modules. This replaces the special-case translation hook restriction. The change does not modify ingestion, chat rendering, or the update staging algorithm; the previous performance evidence still covers the chat workload.

### Round 11 — Separate the desktop runtime and React capabilities

- **Decision:** Put the React context in presentation and give it a type-only contract for requests, subscriptions, and existing plugin controls. The runtime alone exposes event emission and shutdown to composition and QA. The provider still receives the original singleton; do not wrap it or split the event bus.
- **Migration:** Retarget all presentation and QA imports to `backend-context.ts` and type consumers to `backend/contract.ts`. The event map remains a desktop bridge contract, not a hosted protocol. Store and event implementations are unchanged.
- **Safeguard:** The bridge cannot directly import React, React DOM, or the known external GPUIX packages. Local bridge aliases remain allowed. Isolated HMR QA passed before and after the move, retaining the backend across eight remounts. The relocation does not change measured hot-path behavior.

### Round 12 — Give the donation bridge its own capability

- **Decision:** Compose `DonationsApi` into `DesktopApi` without changing its flat request names. Keep credentials, connection state, event publication, and lifecycle with their existing owners. Extract only the bridge that connects donation settings to those owners.
- **Safeguard:** Focused tests cover delegation, the event-loop turn before mutations, the updated sharing snapshot, and OAuth availability when no donation service is installed. The 18 existing donation tests passed before migration; they and the two new bridge tests passed afterward. Isolated donation settings QA passed on both revisions. No donation event delivery or chat hot path changed.

### Round 13 — Invalidate only the Twitch grant that Helix rejected

- **Decision:** Cache the bearer token and expiry as one grant. A late 401 can invalidate only the exact grant used for that request. Comparing bearer strings would not distinguish separate grants with the same token value.
- **Safeguard:** Deterministic tests hold one 401 until a second request has refreshed the grant, with both different and identical bearer values. Both cases required a redundant third grant before the fix. Refresh coalescing, the expiry margin, request deadlines, and the single Helix retry remain unchanged. Kick is outside this slice.

### Round 14 — Coalesce hosted Kick app-grant requests

- **Decision:** Share one in-flight Kick grant across concurrent status and category requests. The common app-grant request owns an 8-second deadline, matching the existing Twitch grant deadline; no caller can cancel the shared request. Keep the 60-second refresh margin and cache only a successfully parsed grant.
- **Safeguard:** Deferred fetch fixtures cover cold and near-expiry coalescing, timeout propagation to all waiters, and recovery on the next call. Before the change, the overlapping requests started four grants instead of two. User OAuth, webhook subscriptions, metadata updates, and downstream Kick data fetches are unchanged; the grant deadline is not a route deadline.

### Round 15 — Bound hosted Kick public reads

- **Decision:** Create one authenticated reader per Kick operation. Its 20-second budget begins before the independently bounded, shared grant lookup and is reused by every batch worker and response body. A per-channel timeout would let 20 waves wait independently. The desktop status poll runs every 30 seconds; this budget bounds the Kick leg, not database authentication or the parallel Twitch leg.
- **Safeguard:** The reader checks the deadline before starting a fetch. Characterization tests preserve single-status and category errors on upstream HTTP failures and the existing batch per-channel offline result. A transport timeout still rejects the batch, allowing the desktop to keep the previous snapshot. Tests also verify that successive batch waves share one signal and do not start queued reads after expiry. No grant retries or user OAuth changes.

### Round 16 — Keep hosted credential errors separate from user OAuth

- **Decision:** Failed app-grant HTTP responses are discarded at the grant boundary. Logs keep the provider and upstream status; public errors no longer include the upstream body or status, so older desktops do not interpret a grant rejection as expired user OAuth. HTTP status and JSON response shapes at the hosted routes are unchanged.
- **Safeguard:** The desktop bridge requires each caller to declare whether the hosted request actually uses platform user credentials. Hosted reads display the localized action and HTTP status without interpreting legacy response bodies; user-token operations keep their existing handling. Tests reproduced the false reconnect prompt and provider-body propagation before the fix. Batch status policy, retry limits, and user OAuth routes are unchanged.

### Round 17 — Use one source for native checkout revisions

- **Decision:** The runtime takes its expected GPUIX and GPUI revisions from the same `native/gpuix/source.json` that drives the builder. A static import embeds the revisions into compiled releases; installed applications do not need the checkout. The native API version, artifact manifest, cache identity, and validation rules are unchanged.
- **Safeguard:** Tests feed the parsed build pins into runtime validation and verify that a wrong GPUI revision is rejected both at startup and when staging an artifact from an alternate source directory. A compiled Linux resolver found the unchanged addon beside the executable with the checkout masked. The isolated `qa:native` fixture fails at `Missing tab-a` both before and after the change.

### Round 18 — Share native source verification between build and packaging

- **Decision:** `scripts/native-source.ts` owns source-manifest parsing, patch checksum verification, and the digest used by the builder and packager. The packager still checks application revisions before reading patches and validates artifact bytes, architecture, and manifest before staging. CI includes the shared module in the artifact cache key.
- **Safeguard:** The digest preserves the normalized manifest, host target, and raw patch bytes in manifest order. Compared against the previous implementation on all five supported targets; all digests match. The Linux addon staged with the original SHA-256, without rebuilding native code.

### Round 19 — Use one TypeScript expectation for the native ABI

- **Decision:** The builder, window capability guard, release smoke, and QA probes share `GPUIX_NATIVE_API_VERSION` from `native-runtime.ts`. The Rust addon still reports its implemented version independently; comparing that value with the application expectation detects mismatches across the boundary. The ABI remains version 3; the native source digest and artifact format are unchanged.
- **Safeguard:** The build cache schema checks the same ABI as the runtime, and CI hashes the module that defines it. Tests reject both older and newer versions. The Linux release and isolated packaged-runtime probe verified ABI 3 with the original addon bytes.

### Round 20 — Give the desktop runtime ownership of the dev listener

- **Decision:** Keep `/dev/inject-chat` and `/dev/hook` in a single dev-only listener with an idempotent stop. Explicit runtime disposal starts forced HTTP shutdown; HMR still reuses the runtime and reads the current debug hook on each request. Production startup and the close-to-tray path are unchanged.
- **Safeguard:** Loopback tests cover the existing response contract, hook replacement, port release, and suppression of a pending request that finishes parsing after disposal. An already-dispatched hook is not cancelled.

### Round 21 — Close the hosted WebSocket and its timers together

- **Decision:** `BackendConnection` owns the 30-second heartbeat alongside its socket and reconnect timer. Runtime disposal closes that connection; disconnect cancels both timers and detaches the actual EventTarget listeners before closing. Ordinary reconnect still uses the existing backoff and retains the 7TV, YouTube, and donation subscribers.
- **Safeguard:** Loopback tests check ping/pong delivery, one heartbeat per connection lifecycle, socket closure, and cancellation of a scheduled reconnect. HMR and close-to-tray do not call disposal. Message decoding and dispatch are unchanged.

### Round 22 — Await OBS overlay shutdown before process exit

- **Decision:** The desktop runtime retains the overlay listener and awaits its shutdown. The listener force-closes active OBS sockets and shares the same stop promise across repeated calls. Quit and existing QA callers await runtime disposal; HMR and close-to-tray still leave the listener running.
- **Safeguard:** A loopback test keeps an OBS socket open during shutdown, verifies the close frame, and rebinds the same port. Broadcasts, overlay URLs, and OAuth handling are unchanged.

### Round 23 — Bound the OAuth callback drain on exit

- **Decision:** Runtime disposal stops accepting OAuth callbacks and gives accepted callbacks up to two seconds to finish before stopping the transport. Track handler completion separately from sockets: closing the browser can release the socket before the handler has saved credentials. Keep dependent runtime services available during the grace period.
- **Safeguard:** On expiry, abort the listener's provider requests and check cancellation immediately before saving credentials or starting account follow-up. Already committed credentials are preserved. The account queue checks cancellation before selecting an account, starting reconnects, or publishing a change. Adapter operations and watched-channel fan-out already started before the deadline are not cancelled in this slice. Loopback tests cover a disconnected browser, an ignored-abort provider response, and port release. Twitch device sign-in and the one-shot listeners retain their existing lifecycle.

### Round 24 — Stop scheduling watched reconnects after OAuth cancellation

- **Decision:** Pass the OAuth cancellation signal through the account queue to watched reconnects. Stop taking new channels when cancelled and check again after waiting for a per-channel predecessor, after disconnect, and before refreshing the sender. Do not release the queue while an adapter operation is still running.
- **Safeguard:** Tests cover cancellation with four disconnects in flight, queued work behind a manual reconnect, and manual recovery afterward. Calls without a signal keep the existing concurrency and error aggregation. Adapter operations already in flight still own their completion.

### Round 25 — Retire stale startup connection completions

- **Decision:** The account-session service tracks startup attempts per platform without putting startup on the account queue. An account action retires its platform's attempt before disconnecting. Runtime disposal retires all startup attempts before the OAuth drain. Only an attempt that still matches the saved active account can subscribe its own channel to 7TV.
- **Safeguard:** Deferred fixtures cover completion while an account transition is still disconnecting, isolation between platforms, and disposal. The adapter operation itself is not cancelled. Startup does not inherit the manual reconnect status policy or change the existing startup failure logging.

### Round 26 — Retire YouTube connection attempts before publishing handles

- **Decision:** Reserve the adapter's connection revision before teardown yields. Disconnect or a newer connect can retire that revision before discovery starts. Clear the old session and relay handles before teardown callbacks; adopt a newly returned handle only while its revision is still current.
- **Safeguard:** Regressions reproduce same-turn disconnect before discovery, a retired attempt refreshing the replacement account, and disconnect during the relay's synchronous initial status. Authenticated gRPC and the anonymous hosted relay keep their existing transport contracts. This fixes the adapter boundary, not runtime-wide adapter disposal or shared gRPC retry timers.

### Round 27 — Retire YouTube retries when a status callback stops the session

- **Decision:** The shared gRPC session checks its retry epoch after notifying listeners and before arming the timer. A synchronous stop or stop-and-start retires that epoch. Desktop OAuth streams and hosted relays use the same rule; backoff, resume tokens, and immediate auth refresh are unchanged.
- **Safeguard:** Regression tests reproduce an extra credential read after stop and a stale retry superseding a replacement stream. The normal reconnect test still exercises cursor replay over loopback gRPC.

### Round 28 — Close watched adapters before their shared transports

- **Decision:** Runtime disposal retires the built-in watched manager after the OAuth grace period and before stopping the sender pool or hosted WebSocket. The manager reuses ordinary channel retirement, joins disconnects already in flight, and ignores new activation requests once disposal starts. The quit path also stops the layout-driven subscription controller; HMR and close-to-tray do not stop it.
- **Safeguard:** Deferred fixtures verify that shutdown cancels the remaining activation work, detaches listeners, releases 7TV ownership, coalesces disconnects, and leaves saved channels untouched. Plugin teardown and own-channel adapters retain their existing lifecycle in this slice.

### Round 29 — Stop own-channel adapters before shared resources

- **Decision:** After OAuth drains, the account-session service closes its queue and shuts down all registered own-channel adapters alongside the watched manager. It joins disconnects already in flight without waiting for connections or queued changes. Runtime disposal waits for both managers before closing the shared sender pool and hosted WebSocket.
- **Safeguard:** Deferred fixtures cover repeated disposal, cancellation of connection follow-up, and suppression of queued account changes. 7TV cleanup releases subscriptions by owner and canonical channel key, preserving watched co-owners. The legacy join/leave surface remains available while the runtime is live.

### Round 30 — Tie pending hosted 7TV subscriptions to the initiating socket

- **Decision:** The WebSocket registry is the authority for whether a pending request may commit. The 7TV manager stages provider results, then checks the initiating socket before updating the cache, registering live subscriptions, or sending a stale-cache fallback. A retired socket stops advancing its resubscribe batch. Already-committed subscriptions still follow the client identity during an overlapping reconnect; closing the current socket still cleans them up.
- **Safeguard:** Real loopback WebSocket tests pause a cache miss across both close-then-reconnect and overlapping replacement. They verify that no retired lookup is published, the old batch never starts its next lookup, and the replacement keeps its subscriptions. Same-socket unsubscribe during a lookup and shared subscription reference counts remain separate work.

### Round 31 — Retire pending 7TV work on unsubscribe

- **Decision:** The 7TV manager reserves each channel in a subscribe command before the first lookup. An unsubscribe or newer subscribe for the same client and channel retires that reservation. Single subscriptions and reconnect batches use the same path. The manager retains the existing socket check and does not serialize unrelated commands behind a provider request.
- **Safeguard:** Loopback tests cover retiring a lookup already in flight and an older batch entry not yet started, preserving unrelated entries and a subsequent subscribe. The wire protocol and committed subscription reference counts are unchanged.

### Rounds 32–33 — Make the hosted 7TV channel the unit of committed ownership

- **Decision:** A live channel owns its viewers and one emote snapshot. The set and user indexes point to live channel records; only the first/last channel changes an upstream subscription. The reverse client index serves disconnect cleanup; dispatch no longer scans all clients. A cached snapshot retains the 7TV user identity for a later rejoin.
- **Safeguard:** A set switch keeps the old subscription until a successful, current lookup commits. Lookup completion cannot overwrite a newer switch or a replaced channel. A new viewer still triggers refresh after expiry; an intervening update prevents an expired lookup from overwriting the live snapshot. Loopback and deferred provider fixtures cover partial detach, shared sets, cache rejoin, and overlapping switches.

### Hosted 7TV transport — Bound the wait for Hello

- **Decision:** An upgraded EventAPI socket must receive a valid Hello within ten seconds. Hello clears that socket's deadline and hands liveness over to the existing heartbeat watchdog. Malformed Hello and early heartbeat frames do not satisfy the deadline. A missed Hello uses the same jittered retry as a remote close; new subscriptions cannot bypass a scheduled retry.
- **Safeguard:** A loopback regression verifies that a malformed first session is retired without sending subscriptions, the next valid session restores the desired subscription exactly once, and an explicit connect does not skip the retry delay. Socket readiness reporting, the upstream and desktop message shapes, and reconnection without RESUME are unchanged. Backfill of missed events remains separate.

### Round 34 — Give EventAPI retries a single scheduler

- **Decision:** A remote close, a missing Hello, a heartbeat timeout, and an upstream reconnect opcode retire the socket through the same retry path. The existing jittered backoff is installed before disconnect notification; neither new demand nor a callback can open a second connection while the retry is pending. Desired subscriptions are unchanged and replay on a valid Hello.
- **Safeguard:** Isolated loopback cases verify the retry delay and one replay after both a heartbeat timeout and an upstream reconnect request. Existing close-code handling and the reset-on-Hello policy are unchanged. Backfill is not part of this transport change.

### Round 35 — Fence YouTube gRPC data continuations

- **Decision:** A stream keeps its existing epoch through each synchronous callback. If a status listener retires it, the data handler skips delivery; if a batch listener retires it, the old batch cannot stop a replacement or report a stale terminal status. Cursor capture still precedes callbacks so an immediate replacement resumes at the same boundary.
- **Safeguard:** Tests independently restart the session from each callback during a terminal batch and verify that the replacement uses the saved cursor and accepts data. The desktop chat benchmark injects normalized messages after the adapter/transport boundary and does not execute this stream handler. Adapter-level delivery within a normalized batch remains a separate investigation.

### Round 36 — Retire YouTube adapter delivery between batch items

- **Decision:** Both desktop YouTube transports pass their connection revision to the same delivery loop. A synchronous listener can retire the connection; the current item finishes notifying listeners, but subsequent messages, events, and moderation do not escape the old connection. The selected-account query still runs at batch entry, not between items.
- **Safeguard:** Relay and OAuth fixtures reconnect from the first message and verify that only the replacement can deliver the rest of a batch. The existing native chat benchmark injects messages after this adapter, so it does not exercise this change.

### Round 37 — Give Twitch fallback polling a terminal lifetime

- **Decision:** Backend disposal stops Twitch activity polling before awaiting other services. `stop()` permanently retires the active watches and queued refreshes; a late watch or account-triggered restart cannot revive them. The explicit capability query remains available and does not schedule polling.
- **Safeguard:** Deferred fixtures verify that stopping during the initial capability lookup suppresses publication, and stopping from a snapshot listener prevents the remaining notification and queued reads. EventSub shutdown and the final chat transcript flush remain separate work.

### Round 38 — Drain chat recording before graceful desktop exit

- **Decision:** The backend disposer awaits the existing SQLite and file-log flush after stopping its producers. It also attempts the flush if teardown fails, and reports a write error without turning it into an exit failure. The normal window/tray quit path already waits for backend disposal before calling `process.exit()`, which does not run the async `beforeExit` fallback.
- **Safeguard:** A headless subprocess boots the actual backend and exits explicitly after recording a final message. It verifies both persisted outputs and a clean exit with a warning if the file destination cannot be written. Updater-initiated exit and OS signals have separate lifetimes and are unchanged.

### Round 39 — Share the graceful desktop exit with updates

- **Decision:** An updater can launch the install helper only when the desktop composition has supplied an exit callback. The helper launch and restart arguments stay unchanged; after handoff, the owner requests normal window shutdown and waits for final session writes before disposing the backend. The normal quit and update paths share a single teardown and diagnostic flush.
- **Safeguard:** If window cleanup stalls, start backend disposal after five seconds; if shutdown itself stalls, stop waiting before the install helper's 60-second limit. Tests cover handoff order, duplicate exit requests, stalled windows, and teardown failures. The singleton wiring takes effect on a fresh process; restarting a pre-change development process is required.

### Round 40 — Retire Twitch EventSub account routing on shutdown

- **Decision:** Stop the account coordinator when backend disposal begins. Late watches and account refreshes cannot recreate clients. The coordinator retains channel ownership while existing transports emit their final AutoMod clears, then releases it. Individual transports remain restartable during normal operation.
- **Safeguard:** The regression verifies that shutdown closes the existing socket once and late commands neither read the active account nor create another connection.

### Round 41 — Skip retired personal-emote requests

- **Decision:** The provider runtime checks the same author-cache identity and lifetime before starting and after awaiting a personal-set read. Replaced or evicted work releases its concurrency slot without calling the provider. Reads already underway can settle, but cannot publish or change the retired entry's retry deadline.
- **Safeguard:** With all provider slots occupied, queue an old personal set and its replacement, then release the slots. Only the replacement reaches the provider. A synchronous subscriber reacting to a new author entry joins its pending read instead of issuing a duplicate.

### Round 42 — Give Twitch activity snapshots a runtime owner

- **Decision:** The desktop backend owns the one activity snapshot broker shared by UI reads and fallback polling. Disposal stops the poller, then retires broker admission and rejects queued snapshots and larger same-channel waiters. Already-started reads can settle; an existing subset still shares the active result. Credential preparation already underway can finish but cannot admit a retired snapshot.
- **Safeguard:** Tests hold an active read open during shutdown, verify that queued and larger requests reject immediately, and check both same-turn retirement and admission after credential preparation. The account-switch identity fence and the live concurrency limit are unchanged.

### Round 43 — Fence channel catalog warmup between provider stages

- **Decision:** A channel warmup checks its runtime lifetime after identity resolution, after native emote and badge reads, and before accepting catalog results or caching failures. A manual reload cannot continue into a new lifetime after waiting for another read or invalidating caches. Already-started provider calls can settle; stopping does not abort them.
- **Safeguard:** Deferred identity, native emote, and cache-invalidation fixtures stop and restart the runtime while each operation is pending. The retired work cannot start the next stage or publish. Concurrency limits and normal account/preference refresh behavior are unchanged. Audit the presence identity lookup and provider stop ordering separately; neither is changed by this slice.

### Round 44 — Retire provider refresh and presence at backend disposal entry

- **Decision:** Stop provider work before the first teardown await. Late channel, account, and preference refreshes cannot repopulate or publish retired state. Presence checks its revision before resolving the 7TV identity and before sending a heartbeat; changes to focus, account, or settings still invalidate it. The hosted socket stays open for adapter-owned 7TV unsubscriptions.
- **Safeguard:** Tests retire a presence pulse before warmup resumes and deliver late provider updates to a stopped runtime. Restart invalidates private catalogs if accounts changed while stopped, then applies saved preferences before serving cached emotes. Already-started calls may settle; activation and plugin teardown before backend disposal keep their existing order.

### Round 45 — Reconcile hosted 7TV catalogs after upstream reconnect

- **Decision:** After a replacement EventAPI session sends Hello, the subscription manager re-reads each retained channel's active set using its resolved platform identity. It uses the same snapshot commit and full-set message as live switches and expiry refreshes, without emitting synthetic chat notices. One batch runs at a time with up to three concurrent reads; a disconnect cancels its work.
- **Safeguard:** A loopback EventAPI test changes the upstream set while disconnected and verifies that an existing viewer receives the new snapshot and upstream subscriptions change. A delayed snapshot cannot overwrite a newer dispatch. Recovery is best effort: a revision conflict allows one retry within the same channel deadline. A failed or incomplete read, or a second conflict, leaves the current snapshot intact. Round 46 distinguishes confirmed absence from an incomplete read. Reconciliation does not wait for upstream subscription acknowledgements or claim gap-free replay.

### Round 46 — Clear confirmed inactive 7TV sets without dropping viewers

- **Decision:** Treat an explicit GraphQL `activeEmoteSet: null` for a known connection as a snapshot without a set ID, distinct from an empty identified set or an incomplete response. On a retained channel, publish an empty catalog through the existing wire message, release only the obsolete set interests, and keep viewers and the user interest for later activation. A channel without an active record or a cached snapshot still does not acquire a user interest for a missing set.
- **Safeguard:** The regression contrasts omission with explicit null, verifies the empty snapshot for existing and late viewers, ignores old-set events, and restores the catalog through the existing user-update path. Existing channel and revision checks apply to empty snapshots as well.

### Round 47 — Preserve the latest channel snapshot across overlapping joins

- **Decision:** While a channel has pending join lookups, retain its most recently detached record independently of cache expiry. A lookup may refresh its original revision, but cannot overwrite a newer detached record or revision. The record is released when the last lookup settles; this does not extend the cache TTL.
- **Safeguard:** A deferred join spans a channel replacement, the replacement's final detach, and cache cleanup. The waiting viewer receives the replacement catalog instead of the stale provider response.

### Round 48 — Keep one owner for a pending 7TV set switch

- **Decision:** A pending switch carries its target and serves as its own identity fence. Repeated events for that target leave the existing lookup and revision untouched. A different target still supersedes the request, including a return to the currently active set.
- **Safeguard:** A duplicate cannot discard a successful lookup by starting a second read that fails. An older response for a superseded target cannot publish even if a later switch names the same target again.

### Round 49 — Make the hosted 7TV GraphQL client the sole operation owner

- **Decision:** Both runtime operations share one catalog field selection and one response decoder. Keep the operation names, variables, and null/omission behavior. Remove the unused parallel SDL, query copies, generated types, and codegen dependencies rather than adding generation or sidecar files to the build.
- **Safeguard:** The client contract test checks the two request envelopes and rejects an incomplete catalog on either path. The production binary still bundles the client without loading query files at runtime.

### Round 50 — Bound both hosted 7TV GraphQL operations

- **Decision:** The GraphQL transport owns a ten-second deadline for each catalog read, covering response headers and body. It composes that deadline with caller cancellation. The subscription manager still owns the separate reconnect budget shared across attempts and decides whether a result can publish.
- **Safeguard:** Offline loopback tests stall headers and a partial response body in native Bun fetch. They verify that the transport deadline and caller cancellation terminate the read and preserve the abort reason.

### Round 51 — Cancel 7TV set reads when their owner retires

- **Decision:** Each pending set switch owns its provider request. A replacement target, a return to the active set, or the final viewer's departure retires that request and cancels its transport. Duplicate targets and partial viewer departures leave it running. The identity fence still rejects late results from providers that ignore cancellation.
- **Safeguard:** Dispatch tests cover replacement, return to the active set, and final detach. The by-ID lookup is also tested with a real loopback response that stalls after headers.

### Round 52 — Cancel 7TV GraphQL reads for retired desktop joins

- **Decision:** Each client/channel reservation owns the pending lookup and its cancellation signal. Unsubscribe or a newer command cancels only the matching reservation; socket close or replacement cancels the old socket's pending work. Committed channel subscriptions still survive overlapping sockets, and a late close cannot cancel the replacement's lookup. Cancellation prevents a subsequent 7TV read; Round 53 also propagates it into Twitch identity resolution.
- **Safeguard:** Offline WebSocket tests verify cancellation before the provider responds, preserve unrelated batch entries, and check both abort-aware and late abort-ignoring results.

### Round 53 — Carry 7TV retirement through Twitch identity lookup

- **Decision:** The hosted Twitch resolver forwards the caller's signal through Helix. A retired caller stops waiting for the shared app grant without cancelling it for other callers. The Helix boundary still owns the eight-second timeout per attempt and the single 401 retry; user-profile reads retain their twelve-second section budget.
- **Safeguard:** Tests cancel a caller during both cold grant acquisition and 401 refresh while another caller succeeds. Identity lookup tests verify that both caller cancellation and the Helix deadline reach the request.

### Round 54 — Separate hosted 7TV cache expiry from catalog mutation

- **Decision:** The cache owns snapshot expiry. Remove unused cache mutation methods and write-only snapshot timestamps; the subscription manager applies emote changes through the catalog helpers without refreshing the TTL.
- **Safeguard:** Tests pin exact alias casing and confirm that the cache returns the same stale snapshot until cleanup, including the five-minute expiry boundary.

### Round 55 — Consolidate backend deployment guidance

- **Decision:** Keep one production runbook and one production Compose model. The old documentation entry points link to the runbook; the compatibility Compose include and standalone Caddy example remain available. Local setup points to the startup schema and distinguishes current desktop OAuth from legacy hosted routes.
- **Safeguard:** CI resolves both production Compose entry points against the same example environment and compares the effective models without starting services.

### Round 56 — Normalize the hosted YouTube key at startup

- **Decision:** The environment parser trims the optional YouTube API key and treats blank values as absent. HTTP channel resolution and the anonymous chat relay use that single value. The relay passes the same checked key to metadata resolution and the upstream stream without parsing it again.
- **Safeguard:** Isolated startup tests cover omitted, blank, whitespace-only, and padded keys. Relay tests continue to cover missing credentials and shared-stream behavior.

### Round 57 — Derive hosted platform validation from the shared catalog

- **Decision:** The shared platform catalog defines the platform IDs and the `Platform` union. One backend schema validates the full set at WebSocket, account route, and PostgreSQL row boundaries. Feature-specific subsets keep their own policies. Existing desktop type imports still erase at runtime; desktop runtime validators and historical migrations are unchanged.
- **Safeguard:** HTTP and WebSocket tests pin accepted IDs, case-sensitive rejection, and the narrower OAuth and donation subsets.

### Round 58 — Use one channel key throughout hosted 7TV

- **Decision:** Reserve the exact platform and channel ID together before a join yields. Reuse that typed key for pending requests, live channels, detached joins, and cache access. Catalog snapshots retain provider IDs but no longer carry a redundant copy of the local channel identity.
- **Safeguard:** Cross-platform dispatch tests pin isolation for the same channel ID, including case and colon preservation on the wire. Existing cache expiry, reconnect, and overlapping join tests continue to exercise snapshot ownership.

### Round 59 — Decode hosted 7TV update variants at ingress

- **Decision:** EventAPI decoding assigns an internal kind to each validated update. Emote updates never fall through to the generic field branch. The subscription manager dispatches on the decoded kind and no longer parses nested emote payloads a second time.
- **Safeguard:** Mixed-field dispatch preserves set and alias renames, notification order, and exact casing. Tests cover forged tags, malformed emotes, and required generic update fields.

### Round 60 — Decode hosted 7TV set-switch requests at ingress

- **Decision:** Decode `user.update` into the user ID and its first usable active-set target. Validate each encountered connection array as a whole before selecting a target; later arrays are not inspected once a target is found. The subscription manager now handles routing and switch lifetime without parsing provider payloads. Malformed connection arrays are reported by the EventAPI decoder, even for users without current subscriptions.
- **Safeguard:** Decoder tests cover ignored fields, malformed entries in the selected array, first-target precedence, and untrusted input targets. Existing dispatch tests cover switch coalescing, cancellation, and publication order.

### Round 61 — Give hosted EventAPI contracts one owner

- **Decision:** EventAPI schemas own the types derived from them. The socket client, subscription manager, emote conversion, and loopback fixtures import the types directly from that boundary. Unused aliases and sub-schema exports are removed; accepted payloads and socket behavior are unchanged.
- **Safeguard:** Workspace typechecks verify the migrated imports; loopback and dispatch tests continue to exercise the actual schemas and transport.

### Round 62 — Share the 7TV GraphQL destination

- **Decision:** Use the shared GraphQL URL for hosted catalog reads, desktop cosmetics requests, and the relay's exact origin/path match. Keep REST and WebSocket routes separate. Remove the unused HTTPS EventAPI constant; the hosted WebSocket default is unchanged.
- **Safeguard:** Pin the deployed destination and relay normalization with fixtures, including empty delimiters. Existing relay tests guard the allowed request bodies and verify that desktop cosmetics use the hosted relay.

### Round 63 — Keep GraphQL result wrappers at the hosted 7TV boundary

- **Decision:** The GraphQL client returns a validated set or a user's catalog projection, not a provider response envelope. The subscription manager owns identity, cache snapshots, and switch behavior. The upstream queries, schemas, and cancellation policy are unchanged.
- **Safeguard:** Lookup tests cover explicit null, omitted results, malformed sets, and cancellation. Dispatch tests continue to distinguish a confirmed inactive set from an incomplete provider response.

### Round 64 — Use one hosted 7TV emote contract

- **Decision:** Use the shared `SevenTVEmote` protocol type for the hosted cache and message production. Map GraphQL and EventAPI data in the emote module and remove the duplicate backend types and field-copy factory.
- **Safeguard:** A GraphQL-to-desktop fixture pins the emitted fields, exact alias, provider emote ID, and image preference. Existing EventAPI dispatch tests cover alias updates and notifications.

### Round 65 — Compose hosted 7TV at the WebSocket boundary

- **Decision:** The WebSocket handlers compose one EventAPI client and subscription manager with a required delivery callback. Importing the manager or image proxy no longer creates or configures the production EventAPI client. Remove the 7TV barrel once all callers import the actual owners.
- **Safeguard:** Dispatch tests own their EventAPI clients; the loopback case verifies subscriptions and dispatches on the same socket. Desktop socket lifetime tests exercise the production composition and retain replacement and cancellation coverage.

### Round 66 — Give the hosted 7TV cache and sweep an explicit owner

- **Decision:** The hosted WebSocket composition creates the catalog cache and schedules its sweep. The subscription manager requires that cache at construction, and importing the cache or manager no longer starts a timer. The process still sweeps every five minutes; stale reads and snapshot identity are unchanged.
- **Safeguard:** Dispatch fixtures use independent caches. A regression test pins two managers using the same channel key with different catalogs: each dispatch mutates only its own catalog without a provider fetch. Socket lifetime tests use the production cache and manager together, and the cache test pins expiry equality and stale reads before a sweep.
- **Verification:** After the local runner recovered, the full Bun gates and 31 isolated cache, EventAPI, and WebSocket lifetime tests passed. Independent review also verified that the isolation test detects either manager using the other's cache.

### Round 70 — Model hosted EventAPI subscriptions by event and object

- **Decision:** The EventAPI client accepts a supported dispatch type and an exact object ID. It owns the `object_id` filter and keeps one ordered registry keyed by the pair. Subscribe, unsubscribe, and replay use the same encoder, without changing the wire commands.
- **Safeguard:** Loopback sessions cover replay order, duplicate operations, and independent update and delete interests for the same object ID.

### Round 71 — Share hosted application grant caching

- **Decision:** One cache implementation owns grant coalescing, expiry and refresh for Twitch and Kick, with a separate instance per provider. Twitch still invalidates by grant identity and retries a Helix 401 once; Kick still returns its read response without retry or invalidation. Caller deadlines and shared grant deadlines stay separate.
- **Safeguard:** Credential tests cover coalescing, expiry, cancellation, failure recovery and late Twitch rejections. A Kick read regression pins 401 passthrough and reuse of the retained grant.

### Round 72 — Reuse the shared OAuth endpoint definitions

- **Decision:** Hosted Kick user authorization and hosted Twitch and Kick application grants import the same endpoint constants as the rest of the workspace. Sharing the destination does not merge the grants, credential owners, or retry policies.
- **Safeguard:** OAuth and grant fixtures pin the existing destination URLs independently of the production constants.

### Round 73 — Give the Kick public REST base one owner

- **Decision:** Desktop and hosted callers build Kick public REST URLs from the shared root and explicit API versions. Channel reads still use v1; category search still uses v2. OAuth, web chatroom lookup, and webhook callback destinations remain separate, as do request policies and the existing `/user` and `/users` paths.
- **Safeguard:** Mocked requests pin the full channel and category read URLs and keep their deadline checks. OAuth, moderation, and command fixtures continue asserting literal destinations independently of the shared base.

### Round 74 — Prevent duplicate provider endpoint literals

- **Decision:** The existing Oxlint quality plugin rejects direct production literals and template prefixes for the consolidated Kick public REST, Kick OAuth, Twitch token, and 7TV GraphQL endpoints outside their shared constants module. Other provider URLs keep their existing owners.
- **Safeguard:** CLI-driven fixtures cover production literals, canonical imports, independent test expectations, and unrelated URLs. The rule is part of the existing lint gate.

### Round 75 — Give Twitch Helix one shared base

- **Decision:** Hosted and desktop requests compose Helix URLs from `TWITCH_HELIX_BASE`. Resource paths, query encoding, credential sources, and retry policies stay with their callers. The profile service's existing transport selection still uses the Twitch API origin.
- **Safeguard:** The endpoint lint rule recognizes the Helix path boundary, without banning the bare Twitch API origin or unrelated paths. Mocked request tests continue to pin independent literal URLs.

### Round 76 — Share equivalent Twitch identity syntax

- **Decision:** The shared identity module owns the lowercase login pattern and the unbounded numeric user ID predicate. Hosted and desktop callers retain their normalization and lookup policies. In particular, decorated numeric names still use the login query and the two resolvers keep their different handling of nested URL prefixes. Case-insensitive checks and feature-specific limits are unchanged.
- **Safeguard:** Resolver tests pin the existing prefix behavior and distinguish an exact numeric ID from an all-digit login with an `@` prefix.

### Round 77 — Make profile source routing explicit

- **Decision:** The hosted profile service selects Helix or public transport at each call site, instead of inferring credentials from a URL prefix. Helix targets are relative to the shared base. Public sources still use plain fetch; deadlines, optional pronoun 404 handling, and partial results are unchanged.
- **Safeguard:** The profile fixture records the two transports independently and pins all eight URLs and their request signals, including the Helix attempt timeout.

### Round 78 — Validate the public profile name history at ingress

- **Decision:** The hosted profile service validates the public response as an array and validates each row before projecting it into the shared profile contract. Invalid logins are skipped, malformed optional timestamp values are treated as absent, and existing string values are preserved. The service still returns up to 50 valid rows in reverse source order and rejects a non-array response only for this section.
- **Safeguard:** Profile fixtures pin the row limit, order, partial recovery, and rejection of non-array replies.

### Round 79 — Share platform command numeric parsing

- **Decision:** The shared channel-tools module owns decimal integer parsing, compound duration parsing, and the command error class. Hosted Kick and desktop Twitch commands pass their own bounds and retain provider-specific unit conversion and request behavior. Error consumers import the class from its owner.
- **Safeguard:** Shared tests pin accepted syntax, inclusive bounds, safe integer rejection, and validation errors. Existing command suites cover each provider's request contract.

### Round 80 — Share strict slash-command syntax

- **Decision:** Local composer commands and both platform executors parse complete slash commands through the shared channel-tools module. The parser keeps free-form arguments intact; only callers that need positional arguments split them into words. Platform membership uses the canonical command list, while local membership, provider capabilities, and prefix-based routing remain separate.
- **Safeguard:** Shared tests pin case folding, whitespace, empty arguments, and rejection of malformed commands. Composer and platform suites still exercise their respective execution and routing policies.

### Round 81 — Centralize moderation timeout policy

- **Decision:** Shared moderation timeout policy owns the Twitch and Kick bounds in seconds and the conversion to whole Kick minutes. Commands, direct moderation services, preset validation, and UI checks use the same bounds. Preset values, provider-specific errors, and UI affordances keep their separate behavior.
- **Safeguard:** Provider fixtures pin the inclusive boundaries and Kick's upward rounding. Settings help and search terms use the same numeric policy rather than duplicating it in copy.

### Round 82 — Give hosted Kick moderation scopes one owner

- **Decision:** Hosted Kick OAuth and moderation entry points use the same scope definitions. The rail requires both capabilities; each write requires only its operation's scope. The legacy OAuth grant, provider calls, and endpoint-specific errors are unchanged.
- **Safeguard:** Offline fixtures pin the exact ordered desktop OAuth scope list, the rail's two-scope requirement, and slash-command error precedence and status.

### Round 83 — Centralize desktop Twitch message and ban scopes

- **Decision:** The desktop moderation scope module owns the Twitch chat-message and banned-user read/manage scope names. OAuth keeps the same requested scopes, the rail still requires both write scopes, and individual writes require only the operation's scope. EventSub accepts either read or manage for each group; pinned-message reads retain their existing account check and fallback.
- **Safeguard:** Offline OAuth fixtures pin the intended read grants, and EventSub fixtures cover both combinations of read/manage alternatives without changing the moderator-role requirement.

### Round 84 — Use the shared Twitch identity rule at profile ingress

- **Decision:** The hosted profile route and service use the shared raw Twitch ID predicate. The route owns its request schema and channel-slug constraint; the service still rejects invalid direct calls before fetching providers. Neither boundary normalizes valid IDs.
- **Safeguard:** Offline route fixtures pin authentication before body reads, the body-length boundary, schema rejection, and the existing 502 handling for malformed JSON or service failure.

### Round 85 — Share the ID rule for Twitch channel lookups

- **Decision:** Hosted profile roles and both emote catalog paths use the shared Twitch ID predicate. Emote catalogs normalize before classifying and the profile role lookup classifies its raw slug; their existing prefix behavior stays distinct.
- **Safeguard:** Fixtures pin leading zeros and the exact provider query for a numeric slug with and without `#`. The shared catalog test also pins bypassing the user lookup for a normalized numeric channel.

### Round 86 — Unify desktop Twitch lookup ID checks

- **Decision:** Desktop mention and Helix user schemas use the shared numeric ID pattern without changing their Zod diagnostics. User-card channel dispatch and badge fallback use the shared predicate, without sharing feature-specific normalization or routing.
- **Safeguard:** Fixtures pin malformed Helix ID diagnostics, numeric login routing, leading-zero preservation, and badge fallback.

### Round 87 — Canonicalize the Twitch GraphQL endpoint and web client ID

- **Decision:** The shared endpoint and a desktop-only public web client ID replace literals in activities, profile banners, and badges. Android TV and Helix client identities stay separate, as do each caller's authentication, timeout, and payload policies.
- **Safeguard:** The endpoint lint rule rejects direct production literals and template prefixes for this path. Offline request fixtures pin the endpoint and client IDs independently.

### Round 88 — Centralize Twitch device and validation endpoints

- **Decision:** Device code initiation and all Twitch token-validation callers use shared endpoint constants. Desktop OAuth, web sessions, and hosted donation identity retain separate request policies, response contracts, and cache behavior.
- **Safeguard:** Endpoint lint covers both exact paths and query template prefixes without claiming unrelated OAuth routes. Offline fixtures keep independent literal endpoints and exercise the existing caller contracts.

### Round 89 — Share the hosted Kick authorization-code request

- **Decision:** The current and legacy Kick flows share the authorization-code form POST and provider HTTP error handling. Each flow still owns its redirect URI, token response schema, and post-exchange behavior. Refresh and application grants are unchanged.
- **Safeguard:** An offline fixture compares both forms, including PKCE encoding and parameter order, and pins both the shared HTTP error and the stricter legacy token contract.

### Round 90 — Derive hosted Kick account token schemas

- **Decision:** Define Kick account token field types once and derive the current exchange and refresh schemas from the legacy response shape. The legacy callback still requires a complete response; exchange validates an optional scope, while refresh intentionally ignores it. Application grant validation stays separate.
- **Safeguard:** The offline response fixture verifies that the same invalid scope is ignored by refresh but rejected by exchange. The legacy callback fixture continues to reject incomplete token responses.

### Round 91 — Share hosted Kick authorization URL construction

- **Decision:** Current and legacy Kick flows share authorization query construction and the base scope list. Only the current flow adds event and moderation scopes. The legacy flow still creates and persists its own PKCE session before returning its URL.
- **Safeguard:** Offline fixtures pin both sets of ordered query parameters, each redirect and scope grant, and the legacy URL's correspondence to the persisted PKCE state and verifier.

### Round 92 — Share the current hosted Kick HTTP paths

- **Decision:** The three current Kick OAuth paths live with their shared request and response contracts. The backend registers routes from those paths and checks each ingress schema against its request type. Desktop callers use the same paths; legacy and loopback endpoints remain separate.
- **Safeguard:** Offline fixtures retain literal route expectations and verify the exact 400 response for malformed JSON, null, and invalid fields across the three endpoints.

### Round 93 — Check desktop Kick response decoders against the wire types

- **Decision:** Desktop decoders for hosted Kick start, exchange, and refresh are checked against their shared response types. The refresh decoder owns its stricter field checks directly, instead of extending an exchange-derived schema and replacing every field. Exchange remains permissive and refresh still ignores unrelated fields such as `scope`.
- **Safeguard:** The offline refresh fixture pins ignoring `scope` while retaining token validation and expiry conversion. Type checks catch drift between the three decoders and their DTOs.

### Round 94 — Share PKCE challenge query fields

- **Decision:** The shared PKCE module owns the challenge field and its S256 method. Hosted Kick, desktop PKCE sessions, and Twir upload authorization keep their own query order, provider parameters, redirect handling, and session lifecycle.
- **Safeguard:** The RFC 7636 vector now checks both query fields. Existing offline flow fixtures continue to cover challenge and verifier correspondence, authorization parameters, and callback behavior.

### Round 95 — Share the hosted desktop credential header name

- **Decision:** The shared protocol defines the desktop credential header for both HTTP and WebSocket. Client injection and server extraction use that name without sharing authentication policy. WebSocket still checks the credential format; HTTP routes retain their existing requirements. Provider tokens and legacy Kick request body fields are separate.
- **Safeguard:** Offline fixtures keep the literal header as an independent wire expectation on desktop requests, hosted ingress, and provider relay isolation.

### Round 96 — Share the hosted WebSocket path

- **Decision:** The shared protocol owns the hosted desktop WebSocket path. The server uses it for upgrades and startup logging, and the desktop uses it for local defaults and release URL derivation. Explicit WebSocket overrides and provider sockets stay separate.
- **Safeguard:** Offline fixtures keep literal URL expectations and cover deployment prefixes, query and fragment removal, explicit overrides, and actual loopback WebSocket connections.

### Round 97 — Separate desktop endpoint derivation from build metadata

- **Decision:** A pure desktop endpoint module owns the local HTTP default and WebSocket URL derivation. Runtime defaults, embedded build metadata, and packaging use it. Packaging no longer loads ambient runtime metadata just to derive a URL; environment precedence and runtime override handling remain unchanged.
- **Safeguard:** Offline fixtures pin the local HTTP and WebSocket defaults, prefixed endpoint derivation, and override behavior.

### Round 98 — Share desktop account token expiry conversion

- **Decision:** Desktop OAuth flows use one conversion from a relative lifetime in seconds to an account expiry in epoch seconds. Each flow still decides which lifetimes are valid or absent. Kick exchange treats zero as absent, Kick refresh still requires a positive integer when present, and millisecond-based caches and services remain separate.
- **Safeguard:** Offline fixtures cover clock rounding, zero and missing expiry, and confirm that a zero-lifetime Kick exchange still stores no expiry.

### Round 99 — Share Twitch refresh rejection classification

- **Decision:** Desktop Twitch user OAuth and Channel Points use the same classifier for an invalid refresh token. Only HTTP 400 or 401 with the normalized provider message qualifies. YouTube refresh, the stored-account rotation fence, and Android TV credential handling remain separate.
- **Safeguard:** An offline fixture runs both Twitch refresh flows against matching and nonmatching status and body combinations and verifies their typed errors.

### Round 100 — Derive the Twitch EventSub reconnect destination policy

- **Decision:** Derive the expected scheme and hostname from the EventSub service's initial endpoint instead of maintaining duplicate literals. Reconnect URLs are still passed through unchanged after the existing checks; socket lifecycle and subscriptions are unchanged.
- **Safeguard:** Offline fixtures pin the initial address, the exact migration address sent to the socket factory, and rejection of foreign destinations.

### Round 101 — Share Twitch EventSub channel key normalization

- **Decision:** The EventSub client and account coordinator share the same watch and moderation lookup key: trim whitespace, remove one leading `#`, and lowercase. The coordinator's ownership check still takes an exact key, and the active account's own username still follows its original path.
- **Safeguard:** Offline fixtures verify that padded aliases share a watch, that moderation lookup removes only one `#`, and that aliases do not pass the exact ownership check.

### Round 102 — Share Twitch catalog and EventSub channel normalization

- **Decision:** Shared Twitch identity owns trimming, stripping one leading `#`, and lowercasing for the catalog, hosted catalog identity lookup, and existing EventSub watch and moderation lookups. Each caller retains its own validation, numeric-ID handling, and cache or subscription policy. Exact EventSub ownership is unchanged.
- **Safeguard:** Offline fixtures cover catalog alias cache reuse, a 26-character alias accepted by the catalog but rejected by hosted identity lookup, numeric IDs with leading zeros, and EventSub alias handling.

### Round 103 — Replace the desktop onboarding inventory with source links

- **Decision:** The desktop contributor guide points to the architecture map, native UI guide, manifest, and feature entry points instead of duplicating a source tree and command implementations. Native QA isolation, the UI/runtime boundary, and the YouTube gRPC requirement remain explicit.
- **Safeguard:** Verify every local link and anchor, check documented scripts against the manifest, and run the workspace gates. No source or build behavior changes.

### Round 104 — Link the hosted contributor guide to runtime owners

- **Decision:** Replace the backend contributor guide's duplicate inventory and obsolete SQL and WebSocket examples with links to the server composition, wire schemas, PostgreSQL stores, and manifest. Keep route-specific authentication, webhook verification, and compatibility rules explicit.
- **Safeguard:** Verify local links, anchors, and referenced scripts against their sources. This slice changes documentation only.

### Round 105 — Link GPUIX runtime guidance to the current bridge

- **Decision:** Replace the duplicate GPUIX topology and obsolete Wails contract description with links to the architecture map and the actual desktop entry point, window manager, and in-process bridge. Keep detailed native behavior and QA guidance in the GPUIX guide.
- **Safeguard:** Verify links and inbound anchors, and check the description against the consumer contract and runtime ownership. No runtime behavior changes.

### Round 106 — Check architecture and onboarding links offline

- **Decision:** Check checkout-relative Markdown link targets in the architecture map and contributor entry points. Use Bun's Markdown parser to distinguish links from examples. External URLs, site-root URLs, and historical documents are outside this check.
- **Safeguard:** `bun run check` reports missing and out-of-checkout paths by source guide and link. It does not validate fragments: Bun and GitHub generate different heading IDs for some headings.

### Round 107 — Compose the desktop translation capability at its owner

- **Decision:** The translation bridge exports its six operations as a capability. `DesktopApi` derives the translation methods from that capability instead of redeclaring and forwarding each method. Consumers still use the same flat API; translation settings, credentials, and provider policy are unchanged.
- **Safeguard:** An offline fixture exercises all six operations through the composed API with in-memory SQLite, including credential setup and removal and a local Morse translation.

### Round 108 — Compose clipboard upload operations at their bridge owner

- **Decision:** The image uploader bridge composes all six clipboard upload methods, including the existing file reader. `DesktopApi` keeps the same flat methods and one-argument Twir connect contract. The test-only browser launcher remains available to direct implementation tests, not through the bridge.
- **Safeguard:** Offline fixtures exercise the composed API with in-memory SQLite and preserve Twir sign-in, cancellation, upload, and disconnect coverage. A type check pins the public connect argument count.

### Round 109 — Compose the desktop user preferences capability

- **Decision:** The user preferences module owns the four async notes and moderation settings methods. `DesktopApi` composes them directly instead of redeclaring and forwarding them. SQLite keys, validation, and the flat consumer contract stay unchanged.
- **Safeguard:** The existing persistence fixtures now exercise the composed API, including reopening the database, isolating notes by platform and user, and rejecting invalid edits without overwriting saved values.

### Round 110 — Isolate the desktop channel actions bridge

- **Decision:** Compose reconnect, emote reload, and player operations from a single bridge to the channel actions service. Derive pass-through inputs from the service and keep the flat consumer API, async settings read, save envelope, and operation-specific unavailable errors.
- **Safeguard:** Offline tests exercise the composed API with real channel actions and inert launch dependencies, both with and without the service configured.

### Round 111 — Share the headless desktop API fixture

- **Decision:** Five headless suites use one fixture to instantiate the real desktop API with inert dependencies. Each suite retains its own database, mocks, and assertions; native QA retains its specialized setup.
- **Safeguard:** Run the same 26 tests before and after the migration in an isolated network namespace. The fixture still rejects attempts to open an external application.

### Round 112 — Compose the desktop chat history capability

- **Decision:** A dedicated bridge owns history queries, user-history filters, transcript export, and logging controls. It selects the configured Twitch history runtime or the existing local operations. Keep recent-message refresh, mention lookup, recording, and storage unchanged.
- **Safeguard:** Existing offline SQLite and Twitch history fixtures exercise the composed API for local fallback, saved settings, log flush, user pagination, provider failure metadata, and transcript export.

### Round 113 — Give release notes one owner

- **Decision:** The release notes module owns GitHub retrieval, response parsing, preview policy, and the one-entry SQLite cache. The desktop API exposes its function directly and derives the signature from it. Keep the warning category and persisted cache format unchanged.
- **Safeguard:** An offline desktop API fixture pins the request, preview cache hit, forced refresh, malformed-response fallback, and a miss for a different version. Existing changelog tests continue to cover presentation policy.

### Round 114 — Compose the desktop updater capability

- **Decision:** The updater bridge owns app version and the four update actions. It adapts only the consumer operations and derives check and download result types from the updater. Automatic checks, package installation, and release notes keep their existing owners.
- **Safeguard:** Offline tests exercise the composed API with and without an updater, preserving the fallback results, service receiver, skip hash, and rejection propagation.

### Round 115 — Give desktop user aliases one data contract

- **Decision:** Define the alias record once in desktop shared code. The SQLite store, desktop API, and presentation state consume the same type without importing a storage or bridge implementation for the DTO. Remove the unused alias type from the retired RPC module.
- **Safeguard:** A headless API fixture reads an existing SQLite row, checks timestamp and field mapping, and verifies that updates preserve the creation timestamp and exact alias text. Empty input and explicit deletion retain their existing behavior.

### Round 116 — Remove the retired webview sender from desktop sign-in

- **Decision:** Desktop auth publishes a single typed sign-in notification. The GPUIX runtime forwards it to the existing `auth_success` event; auth no longer requires adapters for unrelated chat, emote, or update events. Account activation and loopback routing keep their existing owners.
- **Safeguard:** Offline OAuth fixtures cover provider callbacks and shutdown, plus the ordering of channel persistence, awaited account follow-up, and success notification. An abort during follow-up suppresses the notification.

### Round 117 — Retire the last desktop RPC module name

- **Decision:** The history cursor and page types now live in `shared/chat-history.ts`. All storage, bridge, display, test, and QA imports point to that contract; no RPC compatibility module is needed. Remove the unused ambient `three` declarations left by Electrobun.
- **Safeguard:** Compare the moved contract byte-for-byte and run the desktop type checks and offline history suites. This slice changes no runtime logic, cursor fields, or persisted data.

### Round 118 — Keep history queries with the history contract

- **Decision:** `shared/chat-history.ts` owns the query alongside the cursor and page. The store, bridge, and history panel import it directly; the backend no longer re-exports a store type. Filters, pagination, and persistence behavior are unchanged.
- **Safeguard:** Run matched offline history tests and workspace type checks. The import-boundary fixture continues to reject a presentation dependency on a real persistence-owned type.

### Round 119 — Share chat logging settings at the history boundary

- **Decision:** Move `ChatLoggingSettings` beside the history query, cursor, and page. The settings editor, recorder, and file logger import the same contract directly; remove the old backend-only type module. Defaults, validation, and the persisted settings key stay with the recorder.
- **Safeguard:** Compare the settings interface to the baseline and run matched offline logging and history tests. No runtime imports, persistence changes, or rendering changes.

### Round 120 — Share transcript destination policy

- **Decision:** The transcript writer owns path validation and the file collision error. Twitch export uses its preflight before collecting provider history; the writer still opens the destination exclusively to handle collisions after preflight. Local export keeps its existing flush and write order.
- **Safeguard:** Offline tests check that relative paths, paths containing NUL, and existing files fail before a provider request. A second fixture creates the destination during provider collection and verifies that exclusive creation rejects the export without removing the file.

### Round 121 — Share desktop release URL construction

- **Decision:** One pure desktop module owns the release repository and constructs the GitHub API and public release URLs. Both updater constructors, release notes retrieval and fallback, and the changelog action use it. Preserve the caller-specific version and the API response's `html_url` override.
- **Safeguard:** Keep literal expectations in the release notes test and isolated changelog fixture. Run matched offline release/updater tests and the isolated native changelog scenario.

### Round 122 — Centralize changelog preview configuration

- **Decision:** One desktop module interprets the preview flag for both changelog presentation and release notes caching. Presentation still disables preview in production; cache reuse still honors the raw flag unless refresh is requested. Keep the direct `process.env.NODE_ENV` expression so the release build can replace it.
- **Safeguard:** The release notes fixture verifies cache reuse and forced refresh with production `NODE_ENV`. Verify the release build substitution and repeat the isolated native changelog scenario.

### Round 123 — Move changelog acknowledgement out of layouts

- **Decision:** The release notes bridge owns fetching notes and reading or writing the last seen version. Remove the acknowledgement methods from the layout capability; keep the same flat async desktop API and the existing SQLite key with its raw string value.
- **Safeguard:** A headless API fixture covers a missing acknowledgement, reading an existing row, and replacing it without changing the storage format. Re-run the layout and changelog suites and the isolated native changelog scenario.

### Round 124 — Share raw SQLite settings access for three desktop features

- **Decision:** `store/settings-kv.ts` owns parameterized text reads and upserts for release notes, skipped update hashes, and user preferences. Feature modules still own their keys, serialization, validation, and failure behavior. Do not route typed app settings or history and provider paths through this change.
- **Safeguard:** Offline feature suites cover release cache fallback, missing versus empty acknowledgements, note durability, invalid moderation edits, and update behavior. No key or table migration.

### Round 125 — Route layout bridge preferences through the settings store

- **Decision:** The layout bridge uses `store/settings-kv.ts` for generic UI preference values and tab channel IDs. Keep the existing keys, layout-owned tab ID validation, and callback after a successful write. Layout tree storage and mutation are unchanged.
- **Safeguard:** Real SQLite fixtures check missing and empty UI preferences, callback ordering, malformed tab IDs, and the legacy JSON representation with order and duplicates preserved.

### Round 126 — Share translation settings storage

- **Decision:** Translation reads and writes `translation_settings_v1` through `store/settings-kv.ts`. The read primitive also accepts the database already captured by the caller, so an in-flight credential update still reads settings from its original database. Credential storage, validation, and cache invalidation stay with translation.
- **Safeguard:** Real SQLite fixtures pin the legacy key and serialized value, defaults for an empty value, rejection for malformed JSON, and isolation when the active database changes during credential encryption.

### Round 127 — Remove player and streamer-mode SQL from desktop composition

- **Decision:** The runtime uses `store/settings-kv.ts` for player and streamer-mode settings. Keep the persisted keys, player validation, and streamer-mode initialization and error handling at their current boundaries. Do not merge the two settings policies or change the services' lifecycle.
- **Safeguard:** Run the channel actions and streamer-mode suites. Exercise the real runtime against a seeded SQLite profile in the isolated QA launcher, checking both legacy keys, updates, and rejection of an empty player value.

### Round 128 — Retire the unused single-window frame store

- **Decision:** Remove the retired Electrobun frame store, its internal export, and tests that instantiate it directly. GPUIX already restores bounds and supported windows through its session store. Leave the legacy `window_state` row untouched for older binaries; do not add a fallback or migration.
- **Safeguard:** Verify there are no runtime callers of the old store and rerun the active window session suites and isolated native windows scenario.

### Round 129 — Retire the standalone legacy chat layout store

- **Decision:** Remove the unused `ChatLayoutStore`, its internal export, and the tests that exercise only that store. Active layouts still use `WatchedChannelsLayoutStore`. Keep the standalone SQLite `chat_layout` row untouched and preserve the separate `AppSettings.chatLayout` schema and merge behavior.
- **Safeguard:** A real SQLite fixture verifies that editing app settings preserves an embedded legacy layout without modifying the standalone row. Run the active layout and store suites before and after removal.

### Round 130 — Test the live pane resize implementation

- **Decision:** Remove the retired split-view suite, which tested helpers and sample layouts defined entirely inside the test file. Keep the shared legacy layout contract and SQLite compatibility fixture from round 129.
- **Safeguard:** Test the real GPUIX `resizedPair` operation with two deltas from the same drag-start snapshot, verifying that the untouched pane and the original snapshot keep their weights. Existing docking, layout actions, and persistence suites still exercise the live implementation.

### Round 131 — Give desktop layouts one panel capacity rule

- **Decision:** `services/layout-capacity.ts` owns leaf counting and the 64-panel limit. The bridge rejects splitting a full layout, and the store rejects saving oversized layouts, retaining their separate error messages and check order. Remove unused alternate counters and `canAddPanel` methods. The independent feed source limit is unchanged.
- **Safeguard:** A nested layout fixture splits from 63 to 64 panels, checks both rejection messages, and verifies that rejected splits and saves leave the persisted layout intact.

### Round 132 — Share panel-only lookup across layout mutations

- **Decision:** `services/layout-panels.ts` owns the panel counter, capacity, and panel-only lookup. Splitting, channel assignment, and account assignment now use the same lookup. Remove the persistence store's duplicate traversal. General node lookup remains separate because it also matches split nodes.
- **Safeguard:** A SQLite-backed fixture checks that channel assignment still finds a panel when an ancestor split has the same ID, and that a missing panel leaves the saved layout unchanged.

## Acceptance checkpoint

PR #285 passes the [matched acceptance benchmark](benchmarks/2026-11-29-architecture-acceptance/report.md) against `main`. All required CI checks passed on the measured code. This closes the broad refactor pass; the investigations below are optional follow-ups, not acceptance criteria.

## Next investigations

| Priority | Area                                | Evidence and next slice                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| -------- | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| High     | Dependencies and CI                 | The bridge is independent of presentation modules and has a limited consumer contract. Evaluate splitting feature capability groups in `DesktopApi` only where it reduces coupling without changing callers' behavior.                                                                                                                                                                                                                                                                               |
| High     | Hosted credentials, retries, caches | Characterize desktop-to-host authentication separately from platform user OAuth on command routes. Decide how to report unavailable platform data before changing partial batch behavior.                                                                                                                                                                                                                                                                                                            |
| High     | Desktop runtime lifetime            | Desktop listeners and the hosted WebSocket stop on disposal. Both built-in adapter groups stop before shared resources. Audit remaining non-adapter background work separately. Hosted 7TV now has channel-owned subscriptions; investigate reconnect backfill separately. Audit batch delivery interrupted by synchronous disconnect and the remaining direct join/leave entry points. Do not treat a process-level shutdown hook as permission to reboot the singleton after HMR or close-to-tray. |
| High     | Desktop state and presentation      | `gpuix/state/app.ts` mixes backend event projection, chat buffers, and status polling; `gpuix/backend/api.ts` mixes several feature responsibilities. Keep the external seam and isolate one feature at a time. Use existing hot-path baselines before changing stores or ingestion. Audit overlapping UI primitives against actual GPUIX behavior before consolidating them.                                                                                                                        |
| Medium   | Data, API and compatibility         | Map which current and legacy clients own Kick account and OAuth routes, and which readers need the current SQLite settings/history formats. Keep independent single-channel and batch status error contracts while consolidating only equivalent provider calls. Characterize backend HTTP/WS authentication differences before any change.                                                                                                                                                          |
| Medium   | Config, tooling and observability   | Reconcile environment docs against parsers and deployment templates. Inventory retry and log policies before adding generic infrastructure.                                                                                                                                                                                                                                                                                                                                                          |
| Medium   | Docs and developer onboarding       | Root/package `AGENTS.md` and the GPUIX README still contain older runtime, package, and test descriptions. Link to canonical source for architecture, release scripts and generated contracts instead of copying implementation inventories into multiple guides.                                                                                                                                                                                                                                    |

## Awaiting a product or compatibility decision

- Removing legacy hosted Kick OAuth/account endpoints or old profile formats is out of scope until their supported client and upgrade windows are explicit. No removal is assumed by the refactor.
- Existing plugins are supported by the current runtime. Lua compatibility and new plugin capabilities are separate scope; neither is required to simplify ownership of the existing runtime.
