#!/usr/bin/env bash
set -euo pipefail

mode="${1:?Release mode required (auto, full, backend-only)}"
base_ref="${2-}"
target_ref="${3:?Target commit or ref required}"

case "$mode" in
  full)
    echo 'full'
    exit 0
    ;;
  backend-only)
    echo 'backend-only'
    exit 0
    ;;
  auto) ;;
  *)
    echo "Invalid release mode: $mode (expected auto, full, or backend-only)" >&2
    exit 1
    ;;
esac

if test -z "$base_ref"; then
  echo 'full'
  exit 0
fi

if ! base_sha="$(git rev-parse --verify "${base_ref}^{commit}" 2>/dev/null)"; then
  echo 'full'
  exit 0
fi

target_sha="$(git rev-parse --verify "${target_ref}^{commit}")"

if ! git merge-base --is-ancestor "$base_sha" "$target_sha"; then
  echo 'full'
  exit 0
fi

has_files=0
has_backend_change=0

while IFS= read -r -d '' path; do
  has_files=1
  case "$path" in
    packages/backend/* | packages/landing/* | deploy/* | docker/* | docker-compose.yml | .dockerignore | .env.production.example | .github/workflows/backend-build.yml | .github/workflows/backend-deploy.yml | .github/workflows/landing-build.yml)
      has_backend_change=1
      ;;
    docs/*) ;;
    *)
      echo 'full'
      exit 0
      ;;
  esac
done < <(git -c core.quotepath=false diff --name-only -z "$base_sha" "$target_sha")

if test "$has_files" -eq 1 && test "$has_backend_change" -eq 1; then
  echo 'backend-only'
else
  echo 'full'
fi
