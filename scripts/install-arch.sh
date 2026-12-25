#!/usr/bin/env bash
set -euo pipefail

REPO='Satont/twirchat'
PKG_NAME='twirchat'
FORCE=0

usage() {
  cat <<'EOF'
Install or update TwirChat on Arch Linux x86_64 using pacman (.pkg.tar.zst).

Usage:
  install-arch.sh [--force]

Options:
  --force   Reinstall even if the latest release is already installed
  -h, --help  Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --force)
      FORCE=1
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [[ "$(uname -s)" != Linux || "$(uname -m)" != x86_64 ]]; then
  echo 'This installer supports Arch Linux x86_64 only.' >&2
  exit 1
fi

for dependency in curl jq pacman sha256sum; do
  if ! command -v "$dependency" > /dev/null; then
    echo "Install $dependency before running this installer." >&2
    exit 1
  fi
done

echo 'Fetching the latest stable release from GitHub...'
release_json=$(curl --fail --silent --show-error --location "https://api.github.com/repos/$REPO/releases/latest")
version=$(jq --exit-status --raw-output '.tag_name | select(test("^v[0-9]+\\.[0-9]+\\.[0-9]+$"))' <<< "$release_json")
expected_pkgver="${version#v}-1"

installed_version=$(pacman -Q "$PKG_NAME" 2>/dev/null | awk '{print $2}' || true)
if [[ "$FORCE" -eq 0 && -n "$installed_version" && "$installed_version" == "$expected_pkgver" ]]; then
  echo "TwirChat $version ($installed_version) is already installed. Pass --force to reinstall."
  exit 0
fi

pkg_url=$(jq --exit-status --raw-output '
  [.assets[] | select(.name | test("linux-x64.*\\.pkg\\.tar\\.zst$")) | .browser_download_url]
  | select(length == 1) | .[0]
' <<< "$release_json")
checksums_url=$(jq --exit-status --raw-output '
  [.assets[] | select(.name == "SHA256SUMS") | .browser_download_url]
  | select(length == 1) | .[0]
' <<< "$release_json")

download_prefix="https://github.com/$REPO/releases/download/$version/"
if [[ "$pkg_url" != "$download_prefix"* || "$checksums_url" != "${download_prefix}SHA256SUMS" ]]; then
  echo 'The release has unexpected download URLs.' >&2
  exit 1
fi

pkg_filename=${pkg_url##*/}
if [[ ! "$pkg_filename" =~ ^[a-zA-Z0-9._+-]+\.pkg\.tar\.zst$ ]]; then
  echo 'The release has an invalid Arch package filename.' >&2
  exit 1
fi

temporary=$(mktemp -d)
trap 'rm -rf "$temporary"' EXIT

echo "Downloading TwirChat $version (Arch Linux x86_64)..."
curl --fail --silent --show-error --location "$pkg_url" --output "$temporary/$pkg_filename"
curl --fail --silent --show-error --location "$checksums_url" --output "$temporary/SHA256SUMS"

awk -v filename="$pkg_filename" '$2 == filename || $2 == "*" filename { print }' \
  "$temporary/SHA256SUMS" > "$temporary/package.sha256"
if [[ $(wc -l < "$temporary/package.sha256") -ne 1 ]]; then
  echo 'The release must contain exactly one checksum for its Arch package.' >&2
  exit 1
fi
(cd "$temporary" && sha256sum --check --strict package.sha256)

pacman_cmd=(pacman -U)
if [[ "$FORCE" -eq 0 ]]; then
  pacman_cmd+=(--needed)
fi
pacman_cmd+=("$temporary/$pkg_filename")

if [[ "$EUID" -eq 0 ]]; then
  "${pacman_cmd[@]}"
elif command -v sudo > /dev/null; then
  sudo "${pacman_cmd[@]}"
elif command -v doas > /dev/null; then
  doas "${pacman_cmd[@]}"
else
  echo 'Run this script as root or install sudo/doas to run pacman -U.' >&2
  exit 1
fi

if [[ -e "$HOME/.local/bin/twirchat" || -L "$HOME/.local/bin/twirchat" ]]; then
  echo "Note: $HOME/.local/bin/twirchat exists and may shadow /usr/bin/twirchat." >&2
  echo 'Remove old AppImage files if you migrated from the AppImage installation.' >&2
fi

echo "TwirChat $version installed via pacman. Launch it from your application menu or run twirchat."
