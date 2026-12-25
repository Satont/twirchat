# Arch Linux installation and updates (without AppImage)

Every stable TwirChat GitHub Release includes two non-AppImage Linux x86_64 builds alongside the
AppImage:

- **`dev.twirchat.app-linux-x64.pkg.tar.zst`** — native Arch Linux `pacman` package (`pkgname = twirchat`)
  installing `/usr/bin/twirchat`, the XDG `.desktop` entry (`dev.twirchat.app.desktop`), and
  hicolor PNG/SVG icons.
- **`dev.twirchat.app-linux-x64-Portable.tar.gz`** — self-contained portable archive containing the
  `twirchat` binary, `.desktop` file, and icons for rootless or custom-directory installations.

TwirChat renders on the CPU (`softbuffer`) over Wayland or X11 and does not require FUSE, a GPU, or
a Vulkan driver.

> **Important:** In-app Velopack auto-updates only apply to the AppImage build. On Arch Linux
> (`pacman`) and portable `.tar.gz` installations, update by running the commands below when a new
> release is published. Your profile (`~/.twirchat`) and logs (`~/.local/state/twirchat/logs`) are
> preserved across updates.

## Option 1: Install and update with `pacman` (recommended)

### One-command script (install & update)

The [Arch install script](../scripts/install-arch.sh) checks the latest stable GitHub Release,
skips the download if you already have the newest version installed, verifies the package against
`SHA256SUMS`, and installs or upgrades it with `pacman -U`:

```bash
curl -fsSL https://raw.githubusercontent.com/Satont/twirchat/main/scripts/install-arch.sh | bash
```

To **update** later, run the exact same command again. Pass `--force` to reinstall the current
version:

```bash
curl -fsSL https://raw.githubusercontent.com/Satont/twirchat/main/scripts/install-arch.sh | bash -s -- --force
```

Prerequisites: `curl`, `jq`, and `pacman` (`sudo` or `doas` when run as a regular user).

### Manual install and update with `pacman`

Download the latest `.pkg.tar.zst` and `SHA256SUMS` into a fresh temporary directory, verify the
checksum, and install/upgrade with `pacman -U`:

```bash
tmp="$(mktemp -d)"
curl -fsSL -o "$tmp/dev.twirchat.app-linux-x64.pkg.tar.zst" \
  https://github.com/Satont/twirchat/releases/latest/download/dev.twirchat.app-linux-x64.pkg.tar.zst
curl -fsSL -o "$tmp/SHA256SUMS" \
  https://github.com/Satont/twirchat/releases/latest/download/SHA256SUMS
(cd "$tmp" && sha256sum --check --ignore-missing SHA256SUMS)
sudo pacman -U "$tmp/dev.twirchat.app-linux-x64.pkg.tar.zst"
rm -rf "$tmp"
```

Run the same block again whenever you want to update to a newer release.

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

## Option 2: Install and update with the portable `.tar.gz`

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

For the `pacman` package:

```bash
sudo pacman -R twirchat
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
