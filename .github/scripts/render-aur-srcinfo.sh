#!/usr/bin/env bash
set -euo pipefail

pkgbuild_path="$(realpath -- "${1:?PKGBUILD path required}")"
test -f "$pkgbuild_path"
bash -n "$pkgbuild_path"

(
  unset pkgbase pkgname pkgdesc pkgver pkgrel epoch url
  arch=()
  license=()
  makedepends=()
  checkdepends=()
  depends=()
  optdepends=()
  provides=()
  conflicts=()
  replaces=()
  options=()
  backup=()
  source=()
  sha256sums=()

  # shellcheck source=/dev/null
  source "$pkgbuild_path"

  resolved_pkgbase="${pkgbase:-${pkgname:?PKGBUILD must define pkgname}}"
  : "${pkgdesc:?PKGBUILD must define pkgdesc}"
  : "${pkgver:?PKGBUILD must define pkgver}"
  : "${pkgrel:?PKGBUILD must define pkgrel}"
  : "${url:?PKGBUILD must define url}"

  print_list() {
    local key="$1"
    shift
    local value
    for value in "$@"; do
      printf '\t%s = %s\n' "$key" "$value"
    done
  }

  printf 'pkgbase = %s\n' "$resolved_pkgbase"
  printf '\tpkgdesc = %s\n' "$pkgdesc"
  printf '\tpkgver = %s\n' "$pkgver"
  printf '\tpkgrel = %s\n' "$pkgrel"
  if [[ -n "${epoch:-}" ]]; then
    printf '\tepoch = %s\n' "$epoch"
  fi
  printf '\turl = %s\n' "$url"
  print_list arch "${arch[@]}"
  print_list license "${license[@]}"
  if ((${#makedepends[@]} > 0)); then
    print_list makedepends "${makedepends[@]}"
  fi
  if ((${#checkdepends[@]} > 0)); then
    print_list checkdepends "${checkdepends[@]}"
  fi
  if ((${#depends[@]} > 0)); then
    print_list depends "${depends[@]}"
  fi
  if ((${#optdepends[@]} > 0)); then
    print_list optdepends "${optdepends[@]}"
  fi
  if ((${#provides[@]} > 0)); then
    print_list provides "${provides[@]}"
  fi
  if ((${#conflicts[@]} > 0)); then
    print_list conflicts "${conflicts[@]}"
  fi
  if ((${#replaces[@]} > 0)); then
    print_list replaces "${replaces[@]}"
  fi
  if ((${#options[@]} > 0)); then
    print_list options "${options[@]}"
  fi
  if ((${#backup[@]} > 0)); then
    print_list backup "${backup[@]}"
  fi
  if ((${#source[@]} > 0)); then
    print_list source "${source[@]}"
  fi
  if ((${#sha256sums[@]} > 0)); then
    print_list sha256sums "${sha256sums[@]}"
  fi
  printf '\npkgname = %s\n' "$pkgname"
)
