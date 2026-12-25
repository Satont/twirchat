#!/usr/bin/env bash
set -euo pipefail

classifier="$(realpath "$(dirname "$0")/classify-release-scope.sh")"
repo="$(mktemp -d)"
trap 'rm -rf "$repo"' EXIT

git -C "$repo" init -q -b main
git -C "$repo" config user.name 'Test'
git -C "$repo" config user.email 'test@example.com'

commit_files() {
  local message="$1"
  shift
  local file
  for file in "$@"; do
    mkdir -p "$repo/$(dirname "$file")"
    printf '%s\n' "$message" >> "$repo/$file"
  done
  git -C "$repo" add -A
  git -C "$repo" commit -q -m "$message"
  git -C "$repo" rev-parse HEAD
}

assert_scope() {
  local expected="$1"
  local mode="$2"
  local base="$3"
  local target="$4"
  local label="$5"
  local actual
  actual="$(cd "$repo" && bash "$classifier" "$mode" "$base" "$target")"
  if test "$actual" != "$expected"; then
    echo "Expected '$expected' but got '$actual' for: $label" >&2
    exit 1
  fi
}

base="$(commit_files 'initial release' \
  packages/backend/src/index.ts \
  packages/desktop/src/index.ts \
  packages/shared/protocol.ts)"
git -C "$repo" tag v1.0.0 "$base"

# First release without a base tag must be full.
assert_scope full auto '' "$base" 'first release without base'

# Identical commit (empty diff) falls back to full.
assert_scope full auto v1.0.0 "$base" 'empty diff'

# Backend-only changes -> backend-only.
c_backend1="$(commit_files 'backend perf fix' packages/backend/src/index.ts)"
assert_scope backend-only auto v1.0.0 "$c_backend1" 'backend source only'

# Consecutive backend/deploy/docs changes -> still backend-only relative to v1.0.0.
c_backend2="$(commit_files 'backend deploy and docs' \
  deploy/kubernetes/deployment.yaml \
  docker/Caddyfile.prod \
  docker-compose.yml \
  .dockerignore \
  .env.production.example \
  .github/workflows/backend-build.yml \
  .github/workflows/backend-deploy.yml \
  .github/workflows/landing-build.yml \
  docs/releasing.md)"
assert_scope backend-only auto v1.0.0 "$c_backend2" 'backend deploy and docs'

# Landing-only changes -> backend-only (skips desktop release).
c_landing="$(commit_files 'landing copy tweak' \
  packages/landing/app/pages/index.vue \
  packages/landing/nginx.conf)"
assert_scope backend-only auto v1.0.0 "$c_landing" 'landing only'

# Explicit full override forces full even for backend-only diff.
assert_scope full full v1.0.0 "$c_backend2" 'explicit full override'

# Shared package change -> full.
git -C "$repo" checkout -q -b branch-shared "$base"
c_shared="$(commit_files 'shared protocol change' \
  packages/backend/src/index.ts \
  packages/shared/protocol.ts)"
assert_scope full auto v1.0.0 "$c_shared" 'shared package change'

# Lockfile change alongside backend -> full.
git -C "$repo" checkout -q -b branch-lock "$base"
c_lock="$(commit_files 'backend dep update' \
  packages/backend/package.json \
  bun.lock)"
assert_scope full auto v1.0.0 "$c_lock" 'bun.lock change'

# Desktop workflow change -> full.
git -C "$repo" checkout -q -b branch-ci "$base"
c_ci="$(commit_files 'release workflow change' \
  packages/backend/src/index.ts \
  .github/workflows/release.yml)"
assert_scope full auto v1.0.0 "$c_ci" 'release workflow change'

# Docs-only change without any backend/deploy change -> full.
git -C "$repo" checkout -q -b branch-docs "$base"
c_docs="$(commit_files 'docs only' docs/releasing.md)"
assert_scope full auto v1.0.0 "$c_docs" 'docs only'

# Untagged desktop-cpui commit followed by backend-only commit -> full.
git -C "$repo" checkout -q -b branch-mixed-cpui "$base"
commit_files 'untagged desktop-cpui feature' packages/desktop-cpui/src/main.rs > /dev/null
c_mixed_cpui_backend="$(commit_files 'subsequent backend fix after cpui' packages/backend/src/index.ts)"
assert_scope full auto v1.0.0 "$c_mixed_cpui_backend" 'untagged desktop-cpui commit plus backend fix'

# Untagged desktop commit followed by backend-only commit -> full (compared to last desktop release).
git -C "$repo" checkout -q -b branch-mixed "$base"
commit_files 'untagged desktop feature' packages/desktop/src/index.ts > /dev/null
c_mixed_backend="$(commit_files 'subsequent backend fix' packages/backend/src/index.ts)"
assert_scope full auto v1.0.0 "$c_mixed_backend" 'untagged desktop commit plus backend fix'

# Explicit backend-only override skips desktop even when desktop changed.
assert_scope backend-only backend-only v1.0.0 "$c_mixed_backend" 'explicit backend-only override'

# Unknown or non-ancestor base falls back to full.
assert_scope full auto v9.9.9 "$c_backend1" 'missing base tag'
assert_scope full auto "$c_mixed_backend" "$c_backend1" 'non-ancestor base'

# Invalid mode is rejected.
if (cd "$repo" && bash "$classifier" invalid v1.0.0 "$c_backend1" > /dev/null 2>&1); then
  echo 'Invalid release mode was accepted' >&2
  exit 1
fi

echo 'Release scope classification handles backend-only, full, mixed, and override cases.'
