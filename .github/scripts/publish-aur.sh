#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "$0")" && pwd)"
pkgbuild_path="$(realpath -- "${1:?PKGBUILD path required}")"
version="${2:?Release version required}"

test -f "$pkgbuild_path"
bash -n "$pkgbuild_path"

if ! [[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z]+([.-][0-9A-Za-z]+)*)?$ ]]; then
  echo "Invalid release version: $version" >&2
  exit 1
fi

aur_package_name="${AUR_PACKAGE_NAME:-twirchat-bin}"
aur_remote_url="${AUR_REMOTE_URL:-ssh://aur@aur.archlinux.org/${aur_package_name}.git}"
maintainer_name="${AUR_MAINTAINER_NAME:-Satont}"
maintainer_email="${AUR_MAINTAINER_EMAIL:-satontworldwide@gmail.com}"
dry_run="${AUR_DRY_RUN:-0}"
expected_pkgver="${version//-/_}"

work_dir="$(mktemp -d)"
trap 'rm -rf "$work_dir"' EXIT

srcinfo_path="$work_dir/.SRCINFO"
bash "$script_dir/render-aur-srcinfo.sh" "$pkgbuild_path" > "$srcinfo_path"

grep -Fxq "pkgbase = ${aur_package_name}" "$srcinfo_path"
grep -Fxq "pkgname = ${aur_package_name}" "$srcinfo_path"
grep -Fxq $'\t'"pkgver = ${expected_pkgver}" "$srcinfo_path"

if [[ "$aur_remote_url" == ssh://* ]]; then
  known_hosts="$work_dir/known_hosts"
  # Pinned official aur.archlinux.org SSH host keys (Ed25519: SHA256:RFzBCUItH9LZS0cKB5UE6ceAYhBD5C8GeOBip8Z11+4)
  cat > "$known_hosts" <<'EOF'
aur.archlinux.org ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIEuBKrPzbawxA/k2g6NcyV5jmqwJ2s+zpgZGZ7tpLIcN
aur.archlinux.org ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBLMiLrP8pVi5BFX2i3vepSUnpedeiewE5XptnUnau+ZoeUOPkpoCgZZuYfpaIQfhhJJI5qgnjJmr4hyJbe/zxow=
aur.archlinux.org ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABgQDKF9vAFWdgm9Bi8uc+tYRBmXASBb5cB5iZsB7LOWWFeBrLp3r14w0/9S2vozjgqY5sJLDPONWoTTaVTbhe3vwO8CBKZTEt1AcWxuXNlRnk9FliR1/eNB9uz/7y1R0+c1Md+P98AJJSJWKN12nqIDIhjl2S1vOUvm7FNY43fU2knIhEbHybhwWeg+0wxpKwcAd/JeL5i92Uv03MYftOToUijd1pqyVFdJvQFhqD4v3M157jxS5FTOBrccAEjT+zYmFyD8WvKUa9vUclRddNllmBJdy4NyLB8SvVZULUPrP3QOlmzemeKracTlVOUG1wsDbxknF1BwSCU7CmU6UFP90kpWIyz66bP0bl67QAvlIc52Yix7pKJPbw85+zykvnfl2mdROsaT8p8R9nwCdFsBc9IiD0NhPEHcyHRwB8fokXTajk2QnGhL+zP5KnkmXnyQYOCUYo3EKMXIlVOVbPDgRYYT/XqvBuzq5S9rrU70KoI/S5lDnFfx/+lPLdtcnnEPk=
EOF
  chmod 600 "$known_hosts"

  ssh_cmd=(
    ssh
    -o BatchMode=yes
    -o StrictHostKeyChecking=yes
    -o "UserKnownHostsFile=${known_hosts}"
  )

  if [[ -n "${AUR_SSH_PRIVATE_KEY:-}" ]]; then
    key_path="$work_dir/id_aur"
    printf '%s\n' "$AUR_SSH_PRIVATE_KEY" > "$key_path"
    chmod 600 "$key_path"
    ssh_cmd+=(-i "$key_path" -o IdentitiesOnly=yes)
  elif [[ -n "${AUR_SSH_KEY_FILE:-}" ]]; then
    test -f "$AUR_SSH_KEY_FILE"
    ssh_cmd+=(-i "$AUR_SSH_KEY_FILE" -o IdentitiesOnly=yes)
  fi

  printf -v git_ssh_command '%q ' "${ssh_cmd[@]}"
  export GIT_SSH_COMMAND="${git_ssh_command% }"
fi

aur_repo="$work_dir/aur-repo"
git clone "$aur_remote_url" "$aur_repo"

cd "$aur_repo"
if git show-ref --verify --quiet refs/remotes/origin/master; then
  git checkout -B master origin/master
else
  git checkout -B master
fi

cp -- "$pkgbuild_path" "$aur_repo/PKGBUILD"
cp -- "$srcinfo_path" "$aur_repo/.SRCINFO"

if [[ -z "$(git status --porcelain -- PKGBUILD .SRCINFO)" ]]; then
  echo "AUR package ${aur_package_name} is already up to date at v${version}."
  exit 0
fi

git add -- PKGBUILD .SRCINFO
git -c user.name="$maintainer_name" -c user.email="$maintainer_email" \
  commit -m "chore(aur): update ${aur_package_name} to v${version}"

if [[ "$dry_run" == '1' || "$dry_run" == 'true' ]]; then
  echo "Dry run enabled; skipping push to ${aur_remote_url}."
  git show --stat HEAD
  exit 0
fi

git push origin HEAD:master
echo "Published ${aur_package_name} v${version} to ${aur_remote_url}."
