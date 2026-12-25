#!/usr/bin/env bash
set -euo pipefail

directory="$(mktemp -d)"
trap 'rm -rf "$directory"' EXIT
script_dir="$(cd "$(dirname "$0")" && pwd)"
repo_root="$(cd "$script_dir/../.." && pwd)"
verify="$script_dir/verify-release-assets.sh"
printf 'fixture package\n' > "$directory/package.nupkg"
hash="$(sha256sum "$directory/package.nupkg")"
hash="${hash%% *}"
size="$(stat -c %s "$directory/package.nupkg")"
jq -n --arg hash "$hash" --argjson size "$size" '{Assets: [{
  PackageId: "dev.twirchat.app", Version: "1.0.0", Type: "Full",
  FileName: "package.nupkg", SHA256: $hash, Size: $size
}]}' > "$directory/valid.json"
for runtime in linux-x64 win-x64 osx-arm64; do
  cp "$directory/valid.json" "$directory/releases.$runtime.json"
done
bash "$verify" "$directory" 1.0.0

expect_rejection() {
  if bash "$verify" "$directory" 1.0.0 > /dev/null 2>&1; then
    echo "Invalid release assets were accepted: $1" >&2
    exit 1
  fi
}

printf 'corruption' >> "$directory/package.nupkg"
expect_rejection 'package size changed'
printf 'fixture packagE\n' > "$directory/package.nupkg"
expect_rejection 'package checksum changed without changing size'
printf 'fixture package\n' > "$directory/package.nupkg"
for mutation in \
  '.Assets[0].FileName = "missing.nupkg"' \
  '.Assets[0].Version = "0.9.0"' \
  '.Assets[0].FileName = "../outside.nupkg"' \
  '.Assets += .Assets'; do
  jq "$mutation" "$directory/valid.json" > "$directory/releases.linux-x64.json"
  expect_rejection "$mutation"
done
echo 'Release integrity checks reject missing, corrupted, mismatched and unsafe assets.'

package_linux="$script_dir/package-linux-archives.sh"
fixture_bin="$directory/twirchat"
printf '#!/bin/sh\necho twirchat-fixture\n' > "$fixture_bin"
chmod 755 "$fixture_bin"
linux_out="$directory/linux-archives"
SOURCE_DATE_EPOCH=1700000000 bash "$package_linux" \
  "$fixture_bin" "$repo_root/packages/desktop-cpui/assets" 1.0.0 "$linux_out"
test -s "$linux_out/dev.twirchat.app-linux-x64-Portable.tar.gz"
test -s "$linux_out/dev.twirchat.app-linux-x64.pkg.tar.zst"
test -s "$linux_out/PKGBUILD"
bash -n "$linux_out/PKGBUILD"
portable_sha256="$(sha256sum -- "$linux_out/dev.twirchat.app-linux-x64-Portable.tar.gz" | awk '{print $1}')"
grep -Fxq 'pkgname=twirchat-bin' "$linux_out/PKGBUILD"
grep -Fxq 'pkgver=1.0.0' "$linux_out/PKGBUILD"
grep -Fxq "license=('MIT')" "$linux_out/PKGBUILD"
grep -Fxq "provides=('twirchat')" "$linux_out/PKGBUILD"
grep -Fxq "conflicts=('twirchat')" "$linux_out/PKGBUILD"
grep -Fxq "sha256sums=('${portable_sha256}')" "$linux_out/PKGBUILD"

render_srcinfo="$script_dir/render-aur-srcinfo.sh"
bash "$render_srcinfo" "$linux_out/PKGBUILD" > "$directory/generated.SRCINFO"
grep -Fxq 'pkgbase = twirchat-bin' "$directory/generated.SRCINFO"
grep -Fxq 'pkgname = twirchat-bin' "$directory/generated.SRCINFO"
grep -Fxq $'\t''pkgver = 1.0.0' "$directory/generated.SRCINFO"
grep -Fxq $'\t''license = MIT' "$directory/generated.SRCINFO"
grep -Fxq $'\t''provides = twirchat' "$directory/generated.SRCINFO"
grep -Fxq $'\t''conflicts = twirchat' "$directory/generated.SRCINFO"
grep -Fxq $'\t'"sha256sums = ${portable_sha256}" "$directory/generated.SRCINFO"

portable_extract="$directory/portable-extract"
mkdir -p "$portable_extract"
tar -xzf "$linux_out/dev.twirchat.app-linux-x64-Portable.tar.gz" -C "$portable_extract"
test -x "$portable_extract/twirchat/twirchat"
grep -Fxq 'StartupWMClass=dev.twirchat.app' "$portable_extract/twirchat/dev.twirchat.app.desktop"
test -s "$portable_extract/twirchat/icon.png"
test -s "$portable_extract/twirchat/icon.svg"
test -s "$portable_extract/twirchat/LICENSE"

arch_extract="$directory/arch-extract"
mkdir -p "$arch_extract"
zstd -dc "$linux_out/dev.twirchat.app-linux-x64.pkg.tar.zst" | bsdtar -xf - -C "$arch_extract"
grep -Fxq 'pkgname = twirchat-bin' "$arch_extract/.PKGINFO"
grep -Fxq 'pkgbase = twirchat-bin' "$arch_extract/.PKGINFO"
grep -Fxq 'pkgver = 1.0.0-1' "$arch_extract/.PKGINFO"
grep -Fxq 'arch = x86_64' "$arch_extract/.PKGINFO"
grep -Fxq 'license = MIT' "$arch_extract/.PKGINFO"
grep -Fxq 'provides = twirchat' "$arch_extract/.PKGINFO"
grep -Fxq 'conflict = twirchat' "$arch_extract/.PKGINFO"
gzip -dc "$arch_extract/.MTREE" | head -n 1 | grep -Fxq '#mtree'
test -x "$arch_extract/usr/bin/twirchat"
grep -Fxq 'Exec=/usr/bin/twirchat %u' "$arch_extract/usr/share/applications/dev.twirchat.app.desktop"
test -s "$arch_extract/usr/share/icons/hicolor/256x256/apps/dev.twirchat.app.png"
test -s "$arch_extract/usr/share/icons/hicolor/scalable/apps/dev.twirchat.app.svg"
test -s "$arch_extract/usr/share/licenses/twirchat-bin/LICENSE"
if command -v pacman > /dev/null; then
  pacman -Qpi "$linux_out/dev.twirchat.app-linux-x64.pkg.tar.zst" > /dev/null
  pacman -Qpl "$linux_out/dev.twirchat.app-linux-x64.pkg.tar.zst" | grep -Fxq 'twirchat-bin /usr/bin/twirchat'
  pacman -Qpl "$linux_out/dev.twirchat.app-linux-x64.pkg.tar.zst" | grep -Fxq 'twirchat-bin /usr/share/licenses/twirchat-bin/LICENSE'
fi
if command -v namcap > /dev/null; then
  namcap_output="$(namcap "$linux_out/PKGBUILD")"
  if [[ -n "$namcap_output" ]]; then
    echo "namcap reported issues for PKGBUILD:" >&2
    printf '%s\n' "$namcap_output" >&2
    exit 1
  fi
fi
if command -v makepkg > /dev/null && [[ "$EUID" -ne 0 ]]; then
  pkgbuild_test="$directory/pkgbuild-build"
  mkdir -p "$pkgbuild_test"
  cp "$linux_out/PKGBUILD" "$pkgbuild_test/PKGBUILD"
  cp "$linux_out/dev.twirchat.app-linux-x64-Portable.tar.gz" "$pkgbuild_test/twirchat-1.0.0.tar.gz"
  (
    cd "$pkgbuild_test"
    makepkg --printsrcinfo > "$pkgbuild_test/.SRCINFO"
    makepkg --nodeps --clean > /dev/null 2>&1
  )
  diff -u "$pkgbuild_test/.SRCINFO" "$directory/generated.SRCINFO"
  built_pkg="$(find "$pkgbuild_test" -maxdepth 1 -name 'twirchat-bin-1.0.0-1-x86_64.pkg.tar*' -print -quit)"
  test -s "$built_pkg"
  pacman -Qpi "$built_pkg" > /dev/null
  pacman -Qpl "$built_pkg" | grep -Fxq 'twirchat-bin /usr/bin/twirchat'
  pacman -Qpl "$built_pkg" | grep -Fxq 'twirchat-bin /usr/share/applications/dev.twirchat.app.desktop'
  pacman -Qpl "$built_pkg" | grep -Fxq 'twirchat-bin /usr/share/licenses/twirchat-bin/LICENSE'
fi

publish_aur="$script_dir/publish-aur.sh"
aur_remote="$directory/twirchat-bin.git"
git init --bare "$aur_remote" > /dev/null 2>&1
AUR_REMOTE_URL="file://${aur_remote}" AUR_DRY_RUN=1 \
  bash "$publish_aur" "$linux_out/PKGBUILD" 1.0.0 > /dev/null
test -z "$(git --git-dir="$aur_remote" rev-list --all 2>/dev/null)"
AUR_REMOTE_URL="file://${aur_remote}" \
  bash "$publish_aur" "$linux_out/PKGBUILD" 1.0.0 > /dev/null
test "$(git --git-dir="$aur_remote" rev-list --count refs/heads/master)" -eq 1
diff -u "$linux_out/PKGBUILD" <(git --git-dir="$aur_remote" show refs/heads/master:PKGBUILD)
diff -u "$directory/generated.SRCINFO" <(git --git-dir="$aur_remote" show refs/heads/master:.SRCINFO)
AUR_REMOTE_URL="file://${aur_remote}" \
  bash "$publish_aur" "$linux_out/PKGBUILD" 1.0.0 > /dev/null
test "$(git --git-dir="$aur_remote" rev-list --count refs/heads/master)" -eq 1

linux_out_next="$directory/linux-archives-next"
SOURCE_DATE_EPOCH=1700000001 bash "$package_linux" \
  "$fixture_bin" "$repo_root/packages/desktop-cpui/assets" 1.0.1 "$linux_out_next"
AUR_REMOTE_URL="file://${aur_remote}" \
  bash "$publish_aur" "$linux_out_next/PKGBUILD" 1.0.1 > /dev/null
test "$(git --git-dir="$aur_remote" rev-list --count refs/heads/master)" -eq 2
git --git-dir="$aur_remote" show refs/heads/master:.SRCINFO | grep -Fxq $'\t''pkgver = 1.0.1'
echo 'Linux portable tarball, Arch PKGBUILD, AUR .SRCINFO/publish flow, and Arch pacman package build and validate cleanly.'

assemble="$script_dir/assemble-release-assets.sh"
input="$directory/artifacts"
for runtime in linux-x64 win-x64 osx-arm64; do
  mkdir -p "$input/desktop-$runtime"
  cp "$directory/package.nupkg" "$input/desktop-$runtime/package-$runtime.nupkg"
  jq --arg filename "package-$runtime.nupkg" '.Assets[0].FileName = $filename' \
    "$directory/valid.json" > "$input/desktop-$runtime/releases.$runtime.json"
  printf 'Signing: unsigned\n' > "$input/desktop-$runtime/signature-$runtime.txt"
done
cp "$linux_out/dev.twirchat.app-linux-x64-Portable.tar.gz" "$input/desktop-linux-x64/"
cp "$linux_out/dev.twirchat.app-linux-x64.pkg.tar.zst" "$input/desktop-linux-x64/"
cp "$linux_out/PKGBUILD" "$input/desktop-linux-x64/"

bash "$assemble" "$input" "$directory/assembled" 1.0.0
(cd "$directory/assembled" && sha256sum --check --status SHA256SUMS)
expect_assembly_rejection() {
  if bash "$assemble" "$input" "$directory/rejected-$1" 1.0.0 > /dev/null 2>&1; then
    echo "Invalid release assembly was accepted: $1" >&2
    exit 1
  fi
}
printf 'duplicate\n' > "$input/desktop-linux-x64/duplicate.txt"
printf 'duplicate\n' > "$input/desktop-win-x64/duplicate.txt"
expect_assembly_rejection collision
rm "$input/desktop-linux-x64/duplicate.txt" "$input/desktop-win-x64/duplicate.txt"
rm "$input/desktop-linux-x64/signature-linux-x64.txt"
expect_assembly_rejection missing-signature
printf 'Signing: unsigned\n' > "$input/desktop-linux-x64/signature-linux-x64.txt"
rm "$input/desktop-linux-x64/dev.twirchat.app-linux-x64.pkg.tar.zst"
expect_assembly_rejection missing-arch-package
cp "$linux_out/dev.twirchat.app-linux-x64.pkg.tar.zst" "$input/desktop-linux-x64/"
rm "$input/desktop-linux-x64/dev.twirchat.app-linux-x64-Portable.tar.gz"
expect_assembly_rejection missing-portable-tarball
cp "$linux_out/dev.twirchat.app-linux-x64-Portable.tar.gz" "$input/desktop-linux-x64/"
rm "$input/desktop-linux-x64/PKGBUILD"
expect_assembly_rejection missing-pkgbuild
cp "$linux_out/PKGBUILD" "$input/desktop-linux-x64/"
printf 'unexpected checksum file\n' > "$input/desktop-linux-x64/SHA256SUMS"
expect_assembly_rejection supplied-checksums
rm "$input/desktop-linux-x64/SHA256SUMS"
printf 'corruption' >> "$input/desktop-linux-x64/package-linux-x64.nupkg"
expect_assembly_rejection corrupt-package
echo 'Release assembly validates all three target artifact directories and creates checked SHA256SUMS.'

render_downloads="$script_dir/render-release-downloads.sh"
downloads="$directory/downloads"
mkdir "$downloads"
for installer in \
  dev.twirchat.app-win-x64-Setup.exe \
  dev.twirchat.app-osx-arm64-Setup.pkg \
  dev.twirchat.app-linux-x64.AppImage \
  dev.twirchat.app-linux-x64.pkg.tar.zst \
  PKGBUILD \
  dev.twirchat.app-linux-x64-Portable.tar.gz; do
  printf 'fixture installer\n' > "$downloads/$installer"
done
repository_url=https://github.example.com/example/twirchat
bash "$render_downloads" "$downloads" "$repository_url" v1.0.0 > "$directory/downloads.md"
diff -u - "$directory/downloads.md" <<'EXPECTED'
**Download TwirChat**

| Platform | Download |
| --- | --- |
| Windows (x64) | [Installer (.exe)](https://github.example.com/example/twirchat/releases/download/v1.0.0/dev.twirchat.app-win-x64-Setup.exe) |
| macOS (Apple Silicon) | [Installer (.pkg)](https://github.example.com/example/twirchat/releases/download/v1.0.0/dev.twirchat.app-osx-arm64-Setup.pkg) |
| Linux (x64) | [AppImage](https://github.example.com/example/twirchat/releases/download/v1.0.0/dev.twirchat.app-linux-x64.AppImage) |
| Linux (Arch x86_64) | [Pacman package (.pkg.tar.zst)](https://github.example.com/example/twirchat/releases/download/v1.0.0/dev.twirchat.app-linux-x64.pkg.tar.zst) |
| Linux (Arch PKGBUILD) | [PKGBUILD](https://github.example.com/example/twirchat/releases/download/v1.0.0/PKGBUILD) |
| Linux (x64 Portable) | [Tarball (.tar.gz)](https://github.example.com/example/twirchat/releases/download/v1.0.0/dev.twirchat.app-linux-x64-Portable.tar.gz) |
EXPECTED
rm "$downloads/dev.twirchat.app-linux-x64.pkg.tar.zst"
if bash "$render_downloads" "$downloads" "$repository_url" v1.0.0 > /dev/null 2>&1; then
  echo 'Release download table accepted a missing installer' >&2
  exit 1
fi
echo 'Release notes link to all desktop downloads and reject missing assets.'
