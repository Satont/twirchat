#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "$0")" && pwd)"
repo_root="$(cd "$script_dir/../.." && pwd)"
binary_path="$(realpath -- "${1:?Linux binary path required}")"
assets_dir="$(realpath -- "${2:?Desktop assets directory required}")"
version="${3:?Release version required}"
output_dir="$(realpath -m -- "${4:?Output directory required}")"
license_file="$(realpath -- "${5:-$repo_root/LICENSE}")"

test -x "$binary_path"
test -d "$assets_dir"
test -f "$assets_dir/icon.png"
test -f "$assets_dir/icon.svg"
test -f "$license_file"

if ! [[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z]+([.-][0-9A-Za-z]+)*)?$ ]]; then
  echo "Invalid release version: $version" >&2
  exit 1
fi

for dependency in bsdtar gzip install sha256sum tar zstd; do
  if ! command -v "$dependency" > /dev/null; then
    echo "Missing required packaging tool: $dependency" >&2
    exit 1
  fi
done

mkdir -p "$output_dir"
work_dir="$(mktemp -d)"
trap 'rm -rf "$work_dir"' EXIT

build_date="${SOURCE_DATE_EPOCH:-$(date +%s)}"
pkgver_base="${version//-/_}"
pkgver="${pkgver_base}-1"

write_desktop_entry() {
  local destination="$1"
  local exec_command="$2"
  cat > "$destination" <<EOF
[Desktop Entry]
Version=1.0
Type=Application
Name=TwirChat
Comment=Multi-platform chat manager for streamers
Exec=${exec_command} %u
Icon=dev.twirchat.app
Terminal=false
StartupWMClass=dev.twirchat.app
Categories=Network;InstantMessaging;
EOF
  chmod 644 "$destination"
}

maintainer_name="${AUR_MAINTAINER_NAME:-Satont}"
maintainer_email="${AUR_MAINTAINER_EMAIL:-satontworldwide@gmail.com}"
maintainer="${maintainer_name} <${maintainer_email}>"

# 1. Portable Linux x64 tarball
portable_root="$work_dir/portable/twirchat"
mkdir -p "$portable_root"
install -m 755 "$binary_path" "$portable_root/twirchat"
install -m 644 "$assets_dir/icon.png" "$portable_root/icon.png"
install -m 644 "$assets_dir/icon.svg" "$portable_root/icon.svg"
install -m 644 "$license_file" "$portable_root/LICENSE"
write_desktop_entry "$portable_root/dev.twirchat.app.desktop" 'twirchat'
find "$work_dir/portable" -exec touch -h -d "@$build_date" {} +

portable_archive="$output_dir/dev.twirchat.app-linux-x64-Portable.tar.gz"
tar --sort=name --owner=0 --group=0 --numeric-owner \
  -czf "$portable_archive" -C "$work_dir/portable" twirchat
portable_sha256="$(sha256sum -- "$portable_archive" | awk '{print $1}')"

# 2. Arch Linux / AUR PKGBUILD for twirchat-bin (builds from the versioned portable tarball)
pkgbuild_file="$output_dir/PKGBUILD"
cat > "$pkgbuild_file" <<EOF
# Maintainer: ${maintainer}
pkgname=twirchat-bin
pkgver=${pkgver_base}
pkgrel=1
pkgdesc='Multi-platform desktop chat client for Twitch, YouTube, Kick, and VK Play Live'
arch=('x86_64')
url='https://github.com/Satont/twirchat'
license=('MIT')
depends=(
  'glibc'
  'gcc-libs'
  'fontconfig'
  'hicolor-icon-theme'
  'libxkbcommon'
  'libxkbcommon-x11'
  'wayland'
  'libxcb'
)
optdepends=(
  'xdg-utils: open links in the default browser'
  'libnotify: desktop notifications'
  'libcanberra: notification sound effects'
  'pipewire-audio: notification sound playback'
)
provides=('twirchat')
conflicts=('twirchat')
options=('!strip' '!debug')
source=("twirchat-\${pkgver}.tar.gz::https://github.com/Satont/twirchat/releases/download/v${version}/dev.twirchat.app-linux-x64-Portable.tar.gz")
sha256sums=('${portable_sha256}')

package() {
  cd "\${srcdir}/twirchat"
  install -Dm755 twirchat "\${pkgdir}/usr/bin/twirchat"
  install -Dm644 dev.twirchat.app.desktop "\${pkgdir}/usr/share/applications/dev.twirchat.app.desktop"
  sed -i 's|^Exec=twirchat |Exec=/usr/bin/twirchat |' "\${pkgdir}/usr/share/applications/dev.twirchat.app.desktop"
  install -Dm644 icon.png "\${pkgdir}/usr/share/icons/hicolor/256x256/apps/dev.twirchat.app.png"
  install -Dm644 icon.svg "\${pkgdir}/usr/share/icons/hicolor/scalable/apps/dev.twirchat.app.svg"
  install -Dm644 LICENSE "\${pkgdir}/usr/share/licenses/\${pkgname}/LICENSE"
}
EOF
chmod 644 "$pkgbuild_file"

# 3. Arch Linux x86_64 pacman package (.pkg.tar.zst)
arch_root="$work_dir/arch"
install -Dm755 "$binary_path" "$arch_root/usr/bin/twirchat"
install -Dm644 "$license_file" "$arch_root/usr/share/licenses/twirchat-bin/LICENSE"
mkdir -p "$arch_root/usr/share/applications"
write_desktop_entry "$arch_root/usr/share/applications/dev.twirchat.app.desktop" '/usr/bin/twirchat'

for size in 16 32 64 128 256 512; do
  icon_source="$assets_dir/icon.iconset/icon_${size}x${size}.png"
  if [[ -f "$icon_source" ]]; then
    install -Dm644 "$icon_source" \
      "$arch_root/usr/share/icons/hicolor/${size}x${size}/apps/dev.twirchat.app.png"
  fi
done
if [[ ! -f "$arch_root/usr/share/icons/hicolor/256x256/apps/dev.twirchat.app.png" ]]; then
  install -Dm644 "$assets_dir/icon.png" \
    "$arch_root/usr/share/icons/hicolor/256x256/apps/dev.twirchat.app.png"
fi
install -Dm644 "$assets_dir/icon.svg" \
  "$arch_root/usr/share/icons/hicolor/scalable/apps/dev.twirchat.app.svg"

pkg_size="$(du -sb "$arch_root" | awk '{print $1}')"

cat > "$arch_root/.PKGINFO" <<EOF
# Generated by TwirChat release packaging
pkgname = twirchat-bin
pkgbase = twirchat-bin
xdata = pkgtype=pkg
pkgver = ${pkgver}
pkgdesc = Multi-platform desktop chat client for Twitch, YouTube, Kick, and VK Play Live
url = https://github.com/Satont/twirchat
builddate = ${build_date}
packager = ${maintainer}
size = ${pkg_size}
arch = x86_64
license = MIT
provides = twirchat
conflict = twirchat
depend = glibc
depend = gcc-libs
depend = fontconfig
depend = hicolor-icon-theme
depend = libxkbcommon
depend = libxkbcommon-x11
depend = wayland
depend = libxcb
optdepend = xdg-utils: open links in the default browser
optdepend = libnotify: desktop notifications
optdepend = libcanberra: notification sound effects
optdepend = pipewire-audio: notification sound playback
EOF
chmod 644 "$arch_root/.PKGINFO"

find "$arch_root" -exec touch -h -d "@$build_date" {} +

arch_archive="$output_dir/dev.twirchat.app-linux-x64.pkg.tar.zst"
(
  cd "$arch_root"
  export LC_ALL=C
  shopt -s dotglob globstar
  printf '%s\0' **/* | bsdtar -cnf - --format=mtree \
    --options='!all,use-set,type,uid,gid,mode,time,size,sha256,link' \
    --uid 0 --gid 0 --uname root --gname root \
    --null --files-from - --exclude .MTREE | gzip -c -f -n > .MTREE
  chmod 644 .MTREE
  touch -h -d "@$build_date" .MTREE
  printf '%s\0' **/* | bsdtar --no-fflags --no-read-sparse -cnf - \
    --uid 0 --gid 0 --uname root --gname root \
    --null --files-from - | zstd -c -T0 -19 - > "$arch_archive"
)

test -s "$portable_archive"
test -s "$pkgbuild_file"
test -s "$arch_archive"
