# Builds and releases

The native Rust CPUI desktop (`packages/desktop-cpui`) and backend are released together from
stable `vX.Y.Z` Git tags. The first release of this distribution is `v1.0.0`. The tag identifies
the exact source commit; the desktop version and backend image tag use the same version without
`v`.

## Pull requests

The `Quality` workflow validates pull requests and pushes to `main`:

- TypeScript, Oxlint, Oxfmt, project quality rules and generated YouTube protocol consistency.
- Bun tests, including the PostgreSQL account fixture in an isolated test container.
- Rust desktop quality checks (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  and `cargo test --locked`) for `packages/desktop-cpui`.
- Backend and landing Docker builds for `linux/amd64` and `linux/arm64`.
- Native Rust release compilation (`packages/desktop-cpui`), `--twirchat-release-smoke` runtime
  verification, and Velopack packaging on each supported target.

`Required checks` succeeds only after all prerequisite jobs succeed. Pull-request jobs have
read-only repository access and do not publish packages or use signing credentials.
On all three targets, desktop checks run the staged executable with `--twirchat-release-smoke`
from an isolated temporary working directory with ambient backend and mode environment variables
cleared, verifying compile-time `RELEASE_VERSION`, `TWIRCHAT_BACKEND_URL`, derived WebSocket URL,
`appId` (`dev.twirchat.app`), `environment` (`production`), target architecture, and
`velopackStartup: true`.
Windows additionally verifies `VersionInfo.FileDescription == 'TwirChat'` and repeats the
`--twirchat-release-smoke` probe against the `twirchat.exe` packaged inside the generated full
`.nupkg` alongside checking `dev.twirchat.app-win-x64-Setup.exe` and `releases.win-x64.json`.
Linux additionally enforces a `GLIBC <= 2.35` baseline via `objdump -T`, builds and smoke-tests the
portable `.tar.gz`, Arch `PKGBUILD`, and Arch `.pkg.tar.zst` archives (`package-linux-archives.sh`),
launches the packaged `.AppImage` (`APPIMAGE_EXTRACT_AND_RUN=1`) inside the isolated virtual X11
display (`qa:gui` with `Xvfb` and `bwrap`) requiring a painted frame and initialized SQLite profile
database, and extracts the AppImage squashfs to verify `usr/bin/UpdateNix --help` and external
`UpdateNix` + `sq.version` staging and atomic update/restart outside the AppImage mount
(`qa-linux-update.ts`). Screenshots and logs are retained as the `distribution-qa-linux-x64`
artifact.

| Desktop target      | Native build runner | Installer/update channel |
| ------------------- | ------------------- | ------------------------ |
| Linux x64           | Ubuntu 22.04        | `linux-x64`              |
| Windows x64         | Windows 2025        | `win-x64`                |
| macOS Apple Silicon | macOS 15 arm64      | `osx-arm64`              |

Linux builds use Ubuntu 22.04 as the glibc 2.35 baseline. CPUI renders on the CPU through
`softbuffer` over X11 or Wayland and does not require a GPU or Vulkan driver. macOS requires
version 13 or newer (`LSMinimumSystemVersion = 13.0`). Native compilation uses stable Rust
(edition 2024, Rust >= 1.89) on the target architecture; CI caches `~/.cargo/registry`,
`~/.cargo/git`, and `packages/desktop-cpui/target` keyed by host OS, runtime, Rust version,
`packages/desktop-cpui/Cargo.lock`, and `packages/desktop-cpui/Cargo.toml`.

Resource benchmarks are a separate acceptance workflow described in
[the benchmark guide](benchmarks/README.md). They are not run automatically as part of release
packaging, and release builds do not replace measured performance evidence.

## Fast local dev builds

`packages/desktop-cpui/Cargo.toml` configures `[profile.dev]` with `debug = "line-tables-only"` and
disables debuginfo for third-party dependencies and build scripts (`[profile.dev.package."*"]` and
`[profile.dev.build-override]`) to reduce RAM usage, disk footprint, and link times while keeping
file/line backtraces intact.

For faster iteration and lower memory usage on modest machines, heavy optional subsystems are gated
behind default-enabled Cargo features (`updater`, `plugins-js`, `mimalloc`):

```bash
# Lite dev build: skips Velopack/aws-lc-sys, QuickJS + 20 Oxc crates, and C mimalloc.
bun run dev:desktop:lite

# Low-memory dev build: lite feature set capped to 2 parallel rustc jobs to avoid OOM on 8 GB RAM.
bun run dev:desktop:lowmem

# Re-enable embedded JS/TS plugins only when working on plugins:
cargo run --manifest-path packages/desktop-cpui/Cargo.toml --no-default-features --features plugins-js

# Run tests with the same lite feature set (single consolidated integration test binary):
cargo test --manifest-path packages/desktop-cpui/Cargo.toml --no-default-features --locked
```

Additional local speedups (configured in your user `~/.cargo/config.toml`):

- **`sccache`**: set `RUSTC_WRAPPER=sccache` to reuse compiled dependency `.rlib` artifacts across
  branches and clean builds (or point it at a shared read-only S3/R2 bucket with
  `SCCACHE_S3_NO_CREDENTIALS=true`).
- **Fast linker**: use `mold` or `wild` on Linux (`RUSTFLAGS="-C link-arg=-fuse-ld=mold"` with
  `clang`) or `lld-link` on Windows instead of MSVC `link.exe`.
- **Cranelift backend (nightly)**: `rustup component add rustc-codegen-cranelift-preview --toolchain nightly`
  and `CARGO_PROFILE_DEV_CODEGEN_BACKEND=cranelift cargo +nightly run -Z codegen-backend ...`.

## Create a release

For a local native desktop source build, compile `packages/desktop-cpui` with Cargo:

```bash
RELEASE_VERSION=0.0.1-local \
TWIRCHAT_BACKEND_URL=https://chat.twir.app \
cargo build --release --manifest-path packages/desktop-cpui/Cargo.toml --locked
```

The release binary is written to `packages/desktop-cpui/target/release/twirchat-cpui`
(`twirchat-cpui.exe` on Windows). Compile-time environment variables bake release metadata and
desktop OAuth client configuration into the binary:

- `RELEASE_VERSION` — release version embedded in the binary and reported by
  `--twirchat-release-smoke` (must match `vpk pack --packVersion`).
- `TWIRCHAT_BACKEND_URL` — production backend HTTP origin (defaults to `https://chat.twir.app` in
  production and `http://127.0.0.1:3000` when `TWIRCHAT_DEV=1` or `NODE_ENV=development`; runtime
  overrides `CHATRIX_BACKEND_URL` and `CHATRIX_BACKEND_WS_URL` remain supported).
- `TWIRCHAT_TWITCH_CLIENT_ID`, `TWIRCHAT_YOUTUBE_CLIENT_ID`, `TWIRCHAT_YOUTUBE_CLIENT_SECRET`,
  `TWIRCHAT_VKPLAY_CLIENT_ID`, `TWIRCHAT_DONATIONALERTS_CLIENT_ID`, and
  `TWIRCHAT_DONATEX_CLIENT_ID` — desktop OAuth client credentials.

Published desktop versions always come from the release tag rather than local defaults. The
backend executable is built via `bun run build` and written to `packages/backend/.out/backend`.

1. Merge a pull request after its required checks pass.
2. Check that the repository `BACKEND_URL` variable identifies the intended public HTTPS backend.
   The current endpoint is `https://chat.twir.app`. The WebSocket URL is derived from this URL.
   Set the desktop OAuth build configuration described in [Desktop OAuth](../RELEASE.md#desktop-oauth).
   Keep the backend Twitch and Kick app secrets in the deployment environment.
3. Create and push a new stable tag on the intended `main` commit:

   ```bash
   git switch main
   git pull --ff-only origin main
   git tag -a v1.0.0 -m 'TwirChat 1.0.0'
   git push origin v1.0.0
   ```

4. Watch the `Release` workflow. It verifies the version/tag and requires the tagged commit to
   belong to `main`, runs validation, and determines the release scope by comparing the tagged
   commit against the latest published desktop GitHub Release:
   - **Full release** (default whenever anything outside the backend/deploy allowlist changed,
     including `packages/desktop-cpui`, `packages/shared`, lockfiles, or release
     tooling): builds all desktop and backend artifacts, publishes the GitHub Release, and deploys
     the backend.
   - **Backend-only release** (automatic when every changed file since the latest desktop GitHub
     Release is inside `packages/backend/`, `packages/landing/`, `deploy/`, `docker/`,
     `docker-compose.yml`, `.dockerignore`, `.env.production.example`,
     `.github/workflows/backend-*.yml`, `.github/workflows/landing-build.yml`, or `docs/`
     alongside a server/deploy change): skips desktop builds and GitHub Release publication,
     publishes `ghcr.io/satont/twirchat/backend:<version>`, `ghcr.io/satont/twirchat/landing:<version>`,
     and their `:latest` tags, and deploys both through `backend-deploy.yml`. Leaving GitHub Releases
     untouched keeps `/releases/latest`, the Linux installer script, and Velopack delta feeds pointed
     at the latest desktop release.
   - Manual `workflow_dispatch` accepts an optional `mode` input (`auto`, `full`, or
     `backend-only`) to force a full desktop rebuild (for example after rotating OAuth secrets) or
     force a server-only deployment when unreleased desktop commits are already on `main`.
5. For full releases, publication happens after the required builds succeed. The publisher creates
   a draft release (generating notes starting from the previous desktop GitHub Release), uploads
   the installer packages, update feeds and `SHA256SUMS`, then publishes it. Once the GitHub
   Release is public, the `publish-aur` job pushes the updated `PKGBUILD` and `.SRCINFO` for
   `twirchat-bin` to `ssh://aur@aur.archlinux.org/twirchat-bin.git` when the
   `AUR_SSH_PRIVATE_KEY` secret is configured (skipping with a notice otherwise). Server images are
   published at `ghcr.io/satont/twirchat/backend:<version>` and `ghcr.io/satont/twirchat/landing:<version>`
   (plus `:latest`), and `backend-deploy.yml` updates the `production` branch and triggers Argo CD sync.

Use the next unused version for later releases. Never move a published version tag to a different
commit. A failed workflow can be retried for the same unchanged tag; investigate the failed job
before publishing anything manually. A draft is not a successful public release. Keep previous
public versions available for user rollback and delta generation.

GitHub publication does not deploy the backend to a running server. Deploy the matching image
with the operational procedure below. For changes requiring a backend capability, deploy a
backward-compatible backend before users install the new desktop.

## Install and update

Download installers from [GitHub Releases](https://github.com/Satont/twirchat/releases).
Choose the architecture-specific asset and verify it against the same release's `SHA256SUMS`:

```bash
# Linux: run in the directory containing the downloaded installer and SHA256SUMS.
sha256sum --check --ignore-missing SHA256SUMS
```

On macOS use `shasum -a 256 <downloaded-file>` and compare the result with `SHA256SUMS`.
On Windows use `Get-FileHash -Algorithm SHA256 <downloaded-file>` in PowerShell. Checksums
detect damaged or mismatched downloads; they are published alongside the files in GitHub.

Each platform ships a single self-contained native Rust binary packaged with Velopack (no Bun
runtime or external `.node` native addons):

- **Linux (`linux-x64`)**:
  - Self-updating `dev.twirchat.app-linux-x64.AppImage` (`--mainExe twirchat`). During self-update,
    `UpdateNix` and `sq.version` are staged outside the mounted AppImage squashfs so the updater can
    replace the AppImage atomically and restart the updated binary cleanly.
  - AUR `twirchat-bin` package (`yay -S twirchat-bin` / `paru -S twirchat-bin`), Arch Linux
    `PKGBUILD` (`makepkg -si`), prebuilt `dev.twirchat.app-linux-x64.pkg.tar.zst` (`pacman`), and
    portable `dev.twirchat.app-linux-x64-Portable.tar.gz` archives. These non-AppImage builds do
    not run in-app Velopack self-updates; see the
    [Arch Linux install and update guide](arch-linux.md).
- **Windows (`win-x64`)**: Velopack `dev.twirchat.app-win-x64-Setup.exe` (`--mainExe twirchat.exe`)
  and portable archive.
- **macOS (`osx-arm64`)**: `dev.twirchat.app-osx-arm64-Setup.pkg` containing `TwirChat.app`
  (`Contents/MacOS/TwirChat`, `Contents/Resources/icon.icns`, `Contents/Info.plist`).

Velopack CLI is pinned to `1.3.39-g8d2844f`. The package ID remains `dev.twirchat.app` and the
channels are `linux-x64`, `win-x64`, and `osx-arm64`, preserving 1-to-1 OTA upgrade compatibility
for existing `dev.twirchat.app` installations. Each installed package records its
architecture-specific channel, and the updater reads `releases.<channel>.json` from the public
GitHub release. Automatic checks respect the app setting. Users can download an available update
and restart to apply it; development, portable, and Arch `pacman` runs do not use the installed-app
updater.

From the second release onward, packaging downloads the previous full package for the same
channel before generating deltas. A previous feed JSON is not release notes and is not enough
to create a delta. Every published feed must refer to package files uploaded to that release.

### Migration from the old distribution

The old release/tag history was reset when introducing architecture-specific feeds (`linux-x64`,
`win-x64`, `osx-arm64`, `osx-x64`). Previous installers used `linux`, `win`, and `osx` feeds and
must be replaced manually once. Existing installations on the architecture-specific
`dev.twirchat.app` feeds update seamlessly to `packages/desktop-cpui` builds through Velopack.
Back up the desktop profile before reinstalling. The normal production profile is `~/.twirchat`;
preserve it to retain local data.

### Signing status

Releases are unsigned unless `RELEASE_SIGNING=true` is configured. Unsigned macOS packages are not
notarized, and Windows SmartScreen or macOS Gatekeeper may require additional user action. Release
pages and CI logs must not label unsigned artifacts as signed.

Public signing requires a Windows code-signing certificate or supported signing service, and
Apple Developer ID Application/Installer identities plus notarization credentials for macOS.
Pure-Rust `desktop-cpui` binaries use standard macOS hardened runtime (`--options runtime`) without
requiring Bun JIT entitlements, and Windows signing signs the native binary and installer directly
without `.node` exclusions. To enable optional release signing, set the repository variable
`RELEASE_SIGNING=true` and configure the GitHub Actions secrets:

| Platform | Secrets                                                                                                                                                                    |
| -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Windows  | `WINDOWS_CERTIFICATE_BASE64`, `WINDOWS_CERTIFICATE_PASSWORD`                                                                                                               |
| macOS    | `MACOS_CERTIFICATES_P12_BASE64`, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGN_APP_IDENTITY`, `MACOS_SIGN_INSTALL_IDENTITY`, `APPLE_ID`, `APPLE_APP_PASSWORD`, `APPLE_TEAM_ID` |

The macOS P12 must include both Developer ID identities. Enabling signing requires complete
credential sets; missing credentials fail the release job. With signing disabled, each artifact
includes a `signature-<runtime>.txt` file explicitly recording unsigned output. Do not add
certificates or signing passwords to the source tree or release artifacts.

### AUR publication (`twirchat-bin`)

Full desktop releases automatically update the AUR `twirchat-bin` package once the GitHub Release
is public. To enable automated AUR pushes in CI:

1. Generate a dedicated Ed25519 SSH key pair without a passphrase (`ssh-keygen -t ed25519 -f ~/.ssh/id_aur_twirchat -N '' -C 'twirchat-aur-ci'`).
2. Add the public key (`id_aur_twirchat.pub`) to your account on `aur.archlinux.org`.
3. Store the private key (`id_aur_twirchat`) in GitHub **Settings → Secrets and variables → Actions → Secrets** as `AUR_SSH_PRIVATE_KEY`.
4. Optionally override the default Git author (`Satont <satontworldwide@gmail.com>`) using repository variables `AUR_MAINTAINER_NAME` and `AUR_MAINTAINER_EMAIL`.

To publish or re-sync a released version manually from a local checkout (using your configured AUR
SSH key):

```bash
curl -fsSL -O https://github.com/Satont/twirchat/releases/download/v1.28.2/PKGBUILD
bash .github/scripts/publish-aur.sh PKGBUILD 1.28.2
```

## Deploy the backend

The image contains a compiled Bun executable, runs as an unprivileged user, and exposes `/health`
on port 3000. Builder and runtime image digests are pinned in `packages/backend/Dockerfile`.
The build uses the frozen workspace lockfile. Environment files and build caches are excluded
from the Docker context.

Run production commands from the repository root using `docker-compose.yml`. It publishes the backend to
`127.0.0.1:3000` by default, leaves PostgreSQL private to the Compose network and stores
PostgreSQL 18 data at `/var/lib/postgresql` in a named volume. The project name is `twirchat`
and the default image version is `1.0.0`. `docker/docker-compose.yml` is a compatibility include
of this canonical configuration. The include was verified with Docker Compose 2.38.2;
use the root entry point if an older Compose version cannot resolve it.

1. Copy `.env.production.example` to `.env` in the repository root and fill in every required
   value from `packages/backend/src/config.ts`:

   ```bash
   cp .env.production.example .env
   ```

   - `DATABASE_URL` pointing at `twirchat-postgres:5432`, with URL-encoded credentials.
   - `KICK_CLIENT_ID`, `KICK_CLIENT_SECRET`, `KICK_WEBHOOK_URL`, `KICK_WEBHOOK_SECRET`.
   - `TWITCH_CLIENT_ID`, `TWITCH_CLIENT_SECRET`.

   Set the public Kick OAuth redirect URI and the optional `YOUTUBE_API_KEY`
   when using the anonymous gRPC relay. Choose a strong `POSTGRES_PASSWORD` in the
   same file; `POSTGRES_USER` and `POSTGRES_DB` default to `twirchat`. `DATABASE_URL` must use
   the same user, database and password. Keep `PORT=3000` inside the container. Set
   `TWIRCHAT_VERSION` to an immutable release version when upgrading. `BACKEND_PORT` and
   `BACKEND_BIND_ADDRESS` change only the host-side binding.

2. Put a reverse proxy with HTTPS in front of the backend and forward WebSocket upgrades on
   `/ws`. The legacy Kick OAuth callback and webhooks must reach their configured public URLs.
3. Before replacing an existing backend, record its current release tag (`TWIRCHAT_VERSION`)
   and take a database backup:

   ```bash
   docker compose images
   docker compose exec -T twirchat-postgres sh -c 'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" -Fc' > twirchat-before-upgrade.dump
   ```

4. Pull the selected version and start it:

   ```bash
   docker compose pull
   docker compose up -d
   docker compose ps
   curl --fail http://127.0.0.1:3000/health
   docker compose logs --tail 100 twirchat-backend
   ```

   On a first deployment, run the pull/start commands before attempting the backup. Backend
   migrations execute automatically on startup. `/health` confirms HTTP responsiveness;
   inspect migration logs and verify OAuth/chat connections before considering rollout complete.

The client-side OAuth release removes the Twitch and YouTube OAuth endpoints and the Twitch
routes that accepted user credentials. Upgrade desktop clients alongside the backend. The
desktop signs Twitch accounts out once on upgrade. Users sign in again with Device Code Grant
and reconnect YouTube accounts authorized with a previous OAuth client.

For application rollback, set `TWIRCHAT_VERSION` to the previous release tag and repeat pull/start. A binary
rollback is safe only when that version supports the current database schema. For an incompatible
schema change, restore the saved database backup during a coordinated maintenance window.
Never use `docker compose down --volumes` as an upgrade or rollback step.

If the existing PostgreSQL 18 installation used the old `/var/lib/postgresql/data` mount, back up
and migrate its data before starting this composition; changing the mount path is not a database
upgrade. Keep database backups outside the container volume and test restoration separately.

The root composition uses the fixed project name `twirchat`. An older deployment may have used
the directory-derived name `docker`, which gives its volumes a different prefix. Check the existing
project and volume names before upgrading; use `docker compose -p <existing-project> ...` to retain
that project name. A newly created empty volume is not a migration of the existing database.
An older Compose project may also have a differently named volume. Preserve and migrate that
volume explicitly before switching to the stable `twirchat` project name.
