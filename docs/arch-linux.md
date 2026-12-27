# Arch Linux installation and updates (without AppImage)

Every stable TwirChat GitHub Release includes Arch Linux and portable Linux x86_64 assets alongside
the AppImage, and updates the AUR `twirchat-bin` package automatically when AUR publishing is
configured:

- **AUR ([`twirchat-bin`](https://aur.archlinux.org/pkgbase/twirchat-bin))** — prebuilt binary
  package (`provides=('twirchat')`, `conflicts=('twirchat')`) updated from each stable GitHub
  Release.
- **`PKGBUILD`** — ready-to-build Arch `PKGBUILD` for `twirchat-bin`, pinned to the release version
  and SHA-256 checksum of the portable archive (`makepkg -si`).
- **`dev.twirchat.app-linux-x64.pkg.tar.zst`** — prebuilt `pacman` package (`pkgname = twirchat-bin`)
  installing `/usr/bin/twirchat`, `dev.twirchat.app.desktop`, hicolor PNG/SVG icons, and the MIT
  license.
- **`dev.twirchat.app-linux-x64-Portable.tar.gz`** — self-contained portable archive containing the
  `twirchat` binary, `.desktop` file, icons, and `LICENSE` for rootless or custom-directory
  installations.

TwirChat renders on the CPU (`softbuffer`) over Wayland or X11 and does not require FUSE, a GPU, or
a Vulkan driver.

> **Important:** In-app Velopack auto-updates only apply to the AppImage build. On Arch Linux
> (AUR / `pacman` / `makepkg`) and portable `.tar.gz` installations, update using the commands below
> when a new release is published. Your profile (`~/.twirchat`) and logs
> (`~/.local/state/twirchat/logs`) are preserved across updates.

## Option 1: Install and update from the AUR (`twirchat-bin`, recommended)

Using an AUR helper such as `yay` or `paru`:

```bash
yay -S twirchat-bin
# or
paru -S twirchat-bin
```

Subsequent system updates (`yay -Syu` / `paru -Syu`) upgrade `twirchat-bin` automatically whenever a
new stable release is published.

Or build directly from the AUR Git repository with `makepkg`:

```bash
git clone https://aur.archlinux.org/twirchat-bin.git
cd twirchat-bin
makepkg -si
```

## Option 2: Install and update with the release `PKGBUILD` (`makepkg`)

Each release publishes a `PKGBUILD` for `twirchat-bin` with the exact `pkgver`, versioned archive
URL, and `sha256sums` already filled in. Because `source` saves the archive as
`twirchat-${pkgver}.tar.gz`, `makepkg` verifies the checksum automatically and never hits stale
cache collisions on updates.

### Quick install or update (temporary build directory)

```bash
tmp="$(mktemp -d)" && (cd "$tmp" && curl -fsSL -O https://github.com/Satont/twirchat/releases/latest/download/PKGBUILD && makepkg -si --needed) && rm -rf "$tmp"
```

Run the same command again whenever a new TwirChat release is out:

- If you already have the latest version installed, `pacman` skips reinstalling (`--needed`).
- If a newer version is available, `makepkg` downloads and verifies the new tarball, builds the
  package, and upgrades `twirchat-bin` via `pacman`.

### Persistent build directory

If you prefer keeping a dedicated folder (for example `~/src/twirchat-bin`):

```bash
mkdir -p ~/src/twirchat-bin && cd ~/src/twirchat-bin
curl -fsSL -O https://github.com/Satont/twirchat/releases/latest/download/PKGBUILD
makepkg -si --clean --needed
```

To update later, run `curl -fsSL -O https://github.com/Satont/twirchat/releases/latest/download/PKGBUILD && makepkg -si --clean --needed` in the same directory.

Prerequisites: `base-devel` (for `makepkg`) and `curl`.

## Option 3: Install and update with the prebuilt `.pkg.tar.zst` (`pacman -U`)

If you do not want to run `makepkg`, download the prebuilt `.pkg.tar.zst` and `SHA256SUMS` into a
fresh temporary directory, verify the checksum, and install or upgrade with `pacman -U`:

```bash
tmp="$(mktemp -d)"
curl -fsSL -o "$tmp/dev.twirchat.app-linux-x64.pkg.tar.zst" \
  https://github.com/Satont/twirchat/releases/latest/download/dev.twirchat.app-linux-x64.pkg.tar.zst
curl -fsSL -o "$tmp/SHA256SUMS" \
  https://github.com/Satont/twirchat/releases/latest/download/SHA256SUMS
(cd "$tmp" && sha256sum --check --ignore-missing SHA256SUMS)
sudo pacman -U --needed "$tmp/dev.twirchat.app-linux-x64.pkg.tar.zst"
rm -rf "$tmp"
```

Run the same block again to update to a newer release. The AUR package, release `PKGBUILD`, and
prebuilt `.pkg.tar.zst` all use the same package name (`twirchat-bin`, providing `twirchat`), so you
can switch freely between them.

> **Why download to a temporary directory instead of `pacman -U <latest-url>`?**
> `pacman -U https://.../dev.twirchat.app-linux-x64.pkg.tar.zst` caches remote downloads in
> `/var/cache/pacman/pkg/` by filename. Because the `latest/download/` asset filename stays stable
> across releases, a second `pacman -U <url>` can reuse the older cached archive instead of fetching
> the new release. Downloading into a fresh temporary directory avoids stale cache hits and lets you
> verify `SHA256SUMS` first.

### Dependencies

`pacman` resolves the required runtime libraries automatically (`glibc`, `gcc-libs`, `fontconfig`,
`hicolor-icon-theme`, `libxkbcommon`, `libxkbcommon-x11`, `wayland`, `libxcb`). Optional packages
enhance desktop integration:

| Optional package | Purpose                               |
| ---------------- | ------------------------------------- |
| `xdg-utils`      | Open links in your default browser    |
| `libnotify`      | Desktop notifications (`notify-send`) |
| `libcanberra`    | Notification sound effects            |
| `pipewire-audio` | Audio playback via `pw-play`          |

## Option 4: Install and update with the portable `.tar.gz`

Use the portable archive if you do not want a system-wide `pacman` package or do not have root
access.

### Install

```bash
tmp="$(mktemp -d)"
curl -fsSL -o "$tmp/dev.twirchat.app-linux-x64-Portable.tar.gz" \
  https://github.com/Satont/twirchat/releases/latest/download/dev.twirchat.app-linux-x64-Portable.tar.gz
curl -fsSL -o "$tmp/SHA256SUMS" \
  https://github.com/Satont/twirchat/releases/latest/download/SHA256SUMS
(cd "$tmp" && sha256sum --check --ignore-missing SHA256SUMS)
tar -xzf "$tmp/dev.twirchat.app-linux-x64-Portable.tar.gz" -C "$tmp"

install -Dm755 "$tmp/twirchat/twirchat" "$HOME/.local/bin/twirchat"
install -Dm644 "$tmp/twirchat/dev.twirchat.app.desktop" \
  "$HOME/.local/share/applications/dev.twirchat.app.desktop"
install -Dm644 "$tmp/twirchat/icon.svg" \
  "$HOME/.local/share/icons/hicolor/scalable/apps/dev.twirchat.app.svg"
install -Dm644 "$tmp/twirchat/icon.png" \
  "$HOME/.local/share/icons/hicolor/256x256/apps/dev.twirchat.app.png"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
rm -rf "$tmp"
```

Make sure `~/.local/bin` is in your `PATH`, then launch `twirchat` from your terminal or application
menu. You can also run `./twirchat/twirchat` directly from any extracted folder.

### Update

Close TwirChat and rerun the exact same commands above. `install` replaces `~/.local/bin/twirchat`
cleanly while keeping all saved accounts, layouts, and history in `~/.twirchat`.

## Migrating from AppImage

All Linux builds share the same local profile directory (`~/.twirchat`) and log directory
(`$XDG_STATE_HOME/twirchat/logs` or `~/.local/state/twirchat/logs`), so switching from the AppImage
preserves all accounts, tabs, themes, and chat history.

After installing the Arch `pacman` package, remove the old AppImage files if you installed via
`scripts/install-linux.sh` so `~/.local/bin/twirchat` does not shadow `/usr/bin/twirchat` and your
launcher does not show duplicate entries:

```bash
rm -rf "$HOME/.local/share/dev.twirchat.app" \
  "$HOME/.local/bin/twirchat" \
  "$HOME/.local/share/applications/dev.twirchat.app.desktop"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
```

Verify that `which twirchat` resolves to `/usr/bin/twirchat`.

## Uninstall

For the `pacman` / AUR package:

```bash
sudo pacman -R twirchat-bin
```

For the portable installation:

```bash
rm -f "$HOME/.local/bin/twirchat" \
  "$HOME/.local/share/applications/dev.twirchat.app.desktop" \
  "$HOME/.local/share/icons/hicolor/scalable/apps/dev.twirchat.app.svg" \
  "$HOME/.local/share/icons/hicolor/256x256/apps/dev.twirchat.app.png"
```

Your user profile in `~/.twirchat` is left untouched on uninstall; delete it manually if you want a
complete reset.
