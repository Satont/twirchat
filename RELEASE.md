# TwirChat Release Configuration

This document describes the automated release pipeline for TwirChat.

## Overview

The release pipeline is fully automated via GitHub Actions and triggers on:

- Pushing a version tag (e.g., `v1.0.0`)
- Manual workflow dispatch with a version input

## What Gets Released

### Desktop Application

- **Linux**: x64 AppImage (Velopack, `linux-x64`), AUR `twirchat-bin` package, Arch Linux `.pkg.tar.zst` and `PKGBUILD`, and portable `.tar.gz`
- **Windows**: x64 Setup `.exe` (Velopack, `win-x64`)
- **macOS**: Apple Silicon (`osx-arm64`) `.pkg` containing `TwirChat.app`

Velopack also publishes architecture-specific feeds named `releases.linux-x64.json`,
`releases.win-x64.json`, and `releases.osx-arm64.json` to the GitHub Release.

### Backend

- Compiled binary for Linux x64
- Docker image (published to GitHub Container Registry)

## Release Features

### Automatic Changelog

- Generated using conventional commits
- Categorized by commit types (features, fixes, etc.)
- Included in GitHub Release notes

### Environment Configuration

Production desktop builds bake `RELEASE_VERSION` and `TWIRCHAT_BACKEND_URL` into the Rust binary
at compile time (from the `BACKEND_URL` GitHub Actions variable); the backend Docker image is
configured through its own environment.

## How to Create a Release

### Method 1: Push a Tag (Recommended)

```bash
# Create and push a new version tag
git tag v1.0.0
git push origin v1.0.0
```

The workflow will automatically:

1. Generate changelog from commits
2. Build the native Rust CPUI desktop app (`packages/desktop-cpui`) for Linux, Windows, and macOS
3. Create the GitHub Release with release metadata and `SHA256SUMS`
4. Publish Velopack packages for each desktop channel (`linux-x64`, `win-x64`, `osx-arm64`) plus Linux `.pkg.tar.zst`, `PKGBUILD`, and `.tar.gz` archives
5. Update the AUR `twirchat-bin` repository (`PKGBUILD` and `.SRCINFO`) when `AUR_SSH_PRIVATE_KEY` is configured
6. Build backend and landing Docker images

### Method 2: Manual Trigger

1. Go to GitHub Actions -> Release workflow
2. Click "Run workflow"
3. Enter version (e.g., `v1.0.0`)
4. Click "Run workflow"

## Environment Variables

Create a `.env` file based on `.env.example`:

```bash
cp .env.example .env
```

Required variables for production:

- `CHATRIX_BACKEND_URL` - Backend HTTP endpoint
- `CHATRIX_BACKEND_WS_URL` - Backend WebSocket endpoint

Optional variables:

- `AUTH_SERVER_PORT` - Local auth callback port (production: 45821, development: 55821)
- `OVERLAY_SERVER_PORT` - Overlay server port (production: 45823, development: 55823)
- `DB_PATH` - SQLite database path

Desktop `dev` explicitly uses development mode; `start` and release builds use
production. Default desktop ports are 10000 higher outside production, so both
instances can run together. Explicit port overrides are used unchanged.
The development-only injection server defaults to 55824 (`DEV_SERVER_PORT`).

### Desktop OAuth

- **Twitch** uses Device Code Grant. Register a Twitch app with the **Public** client type and
  set `TWIRCHAT_TWITCH_CLIENT_ID` for source runs and release builds. The backend uses a separate
  **Confidential** Twitch app for its public Helix requests.
- **YouTube** uses a Google **Desktop app** OAuth client with the YouTube Data API enabled.
  Set `TWIRCHAT_YOUTUBE_CLIENT_ID` and `TWIRCHAT_YOUTUBE_CLIENT_SECRET` for source runs and
  release builds. These installed-app credentials are distributed with the desktop. Google
  redirects to `http://127.0.0.1:45821/auth/youtube/callback` in production and port 55821 in
  development.
- **Kick** uses the existing backend OAuth configuration. Register
  `http://localhost:45821/auth/kick/callback` for production and port 55821 for development.
- **VK Play Live** uses ImplicitFlow with a public OAuth client, so no app secret is shipped
  or kept on the backend. Set `TWIRCHAT_VKPLAY_CLIENT_ID` for source runs and release builds,
  and register `http://127.0.0.1:45821/auth/vkplay/callback` (port 55821 in development) in
  the [VK Video Live developer cabinet](https://dev.live.vkvideo.ru/). Implicit tokens cannot
  be refreshed; when one expires, sign in again.

For GitHub release builds, set the `TWIRCHAT_` OAuth values above as repository secrets in
**Settings → Secrets and variables → Actions → Secrets**. `TWIRCHAT_VKPLAY_CLIENT_ID` and
`TWIRCHAT_DONATIONALERTS_CLIENT_ID` are optional.

The first launch after upgrading signs out all saved Twitch accounts and clears their stored
Twitch web sessions. Sign in again through Device Code Grant. The reset runs once per local
profile, and watched channels and their account assignments are preserved.
Reconnect YouTube accounts authorized with a previous OAuth client.

OBS URLs copied from settings use the active overlay listener port, including when an older
settings file contains port 45823.

## Docker Deployment

Follow the [backend deployment guide](docs/releasing.md#deploy-the-backend) for production
configuration, backups, upgrades, and rollback.

## Local Build

### Desktop (Rust CPUI)

```bash
# Development
cargo run --manifest-path packages/desktop-cpui/Cargo.toml

# Production binary
RELEASE_VERSION=0.0.1-local \
TWIRCHAT_BACKEND_URL=https://chat.twir.app \
cargo build --release --manifest-path packages/desktop-cpui/Cargo.toml --locked
```

The compiled native binary (`packages/desktop-cpui/target/release/twirchat-cpui`) embeds all
fonts, icons, and runtime assets directly into a single self-contained executable.

### Backend

```bash
cd packages/backend

# Development
bun run dev

# Compile to binary
bun run build:prod

# Docker build (from repository root)
cd ../..
docker build -f packages/backend/Dockerfile -t twirchat-backend .
```

## Desktop Updates (Velopack)

The desktop application uses Velopack for distribution and automatic updates:

- **Self-contained**: desktop artifacts are a single compiled Rust binary, wrapped into a
  `TwirChat.app` bundle on macOS, before `vpk pack`.
- **Automatic checks**: packaged builds initialize Velopack at startup and check for updates on
  startup and periodically while automatic update checks are enabled.
- **In-app flow**: available updates appear as an in-app toast; users can download the update and
  restart to apply it through Velopack.
- **Stable only**: only stable version tags (`vX.Y.Z`) trigger a full Velopack release. Prerelease,
  beta, nightly, and unprefixed semver tags are rejected by the release contract.
- **Platform feeds**: stable updates are provided through `releases.linux-x64.json`,
  `releases.win-x64.json`, and `releases.osx-arm64.json`.
- **No signing**: current releases are unsigned and do not include Apple notarization or Windows code
  signing.

## Troubleshooting

### Build Failures

1. Check that all secrets are set in GitHub repository settings
2. Ensure `bun.lock` is committed and up to date
3. Verify all dependencies are properly declared in package.json

### Missing Artifacts

If artifacts are missing from the release:

1. Check the workflow logs for platform failures and packaging verifier output
2. Verify the desktop-rust app artifact upload step completed successfully
3. Check artifact retention settings (default: 90 days)

### Docker Push Failures

Ensure the GitHub token has proper permissions:

- Go to Settings -> Actions -> General
- Enable "Read and write permissions" for workflows
