<p align="center">
  <img src=".github/screenshots/preview.png" alt="TwirPreview">
</p>

<h1 align="center">
    TwirChat
</h1>

<p align="center">
    <strong>
        A desktop chat client for Twitch, YouTube, Kick, and VK Play Live <br/>
    </strong>
    A lightweight chat app for Linux, macOS and Windows
</p>

<p align="center">
  <a href="https://github.com/Satont/twirchat/releases/latest">
      <strong>
          Download TwirChat
      </strong>
  </a>
</p>

<p align="center">
  <a href="#features">Features</a> · <a href="#resource-usage">Resource usage</a> · <a href="#installation-and-updates">Installation</a> ·<br>
  <a href="#comparison-with-chatterino">Comparison</a> · <a href="#development-and-self-hosting">Development</a>
</p>

## Features

![TwirChat with Twitch and Kick chats in side-by-side panes](.github/screenshots/chat-workspace.png)

_Screenshots show the TwirChat desktop app with demo channels, accounts, messages, donation events,
and OBS data._

### Multi-platform chat

Read your connected Twitch, YouTube, and Kick channels together in **My channels**. Keep other
chats open in tabs or split panes, and follow activity across platforms in one workspace.

### Workspaces, tabs, and split panes

Use tabs and movable split panes to keep several chats visible at once. Open the same channel in
more than one pane when you want to read and send from different accounts side by side.

### Accounts and sending

Add your accounts in **Platforms**. Open the same Twitch or Kick chat in two panes, then use the
account icon next to each message box to choose which saved account sends from that pane. In the
example below, the left pane sends as **@pixelharbor** and the right sends as **@harbormod**.

![The same Twitch chat in two panes with different senders and the account picker open](.github/screenshots/pane-accounts.png)

<details>
<summary>See saved accounts in Platforms</summary>

![Platforms screen with connected and saved accounts](.github/screenshots/platforms.png)

</details>

### Chat tools

Use highlights, ignores, filters, and mention alerts to keep track of busy chats. Search across
open chats, export saved history, and translate individual messages or set up automatic
translation. The composer supports replies, emote and command completion, and custom commands.

### Emotes and identity

TwirChat supports 7TV, BetterTTV, and FrankerFaceZ emotes alongside platform emotes. You can keep
emote favorites and display 7TV name paints where supported.

### Moderation and user tools

Review Twitch AutoMod holds in the chat where they happened. With the required permissions, select
**Allow** or **Deny** directly in the held message's row. TwirChat also supports message deletion,
timeouts, and bans in Twitch and Kick.

![My channels with a Twitch AutoMod hold and its Allow and Deny controls, plus a DonationAlerts notification](.github/screenshots/automod-and-donationalerts.png)

Click a username to open the user card. Check their profile or chat history, leave a note, or use
moderation actions for the current channel. You can pin the card or open it in a separate window.

![A TwirChat user card open over chat with profile, moderation, notes, and history tabs](.github/screenshots/user-card.png)

### Donations

Connect **DonationAlerts** or **DonatePay** in **Settings → Donations** to see donation alerts among
your messages in **My channels**. You can also share those alerts with viewers who use TwirChat in
your Twitch or Kick chat.

### OBS Remote and overlay

Use **OBS Remote** to switch scenes, show or hide sources, adjust audio, and control streaming and
recording through OBS WebSocket. To put chat on stream, copy the browser source URL from
**Settings → OBS overlay**.

![OBS Remote with a connected profile, scene controls, and an audio mixer](.github/screenshots/obs-remote.png)

From chat, you can also manage Twitch polls, predictions, and channel point rewards and edit Twitch
or Kick stream titles and categories.

### Appearance and settings

Settings groups appearance, chat rules, notifications, privacy, shortcuts, and integrations in one
searchable screen. Choose English or Russian under **Appearance**.

![TwirChat Settings with the Appearance section and theme presets visible](.github/screenshots/theme-preview.png)

Open **Settings → General → Appearance** to try presets such as Ocean, Paper, Dracula, and
Catppuccin. Choose **Custom** under **Theme** and enter the five hex colors below to recreate either
example. The colors preview as you type. Select **Save changes** to keep the palette.

| Color      | Dusk      | Daybreak  |
| ---------- | --------- | --------- |
| Background | `#271c29` | `#eef4f7` |
| Surface    | `#38283a` | `#fbfdff` |
| Text       | `#fbe9db` | `#182b38` |
| Muted text | `#c0a8b5` | `#516675` |
| Accent     | `#ffc576` | `#1d677d` |

![The same chat in the Dusk and Daybreak custom palettes](.github/screenshots/theme-gallery.png)

Open **Chat appearance** from the chat toolbar to switch between **Modern** and **Compact** rows,
change the font size, or toggle avatars, badges, and timestamps. The sample chat updates as you
change the options.

### Clipboard image uploads

Open **Settings → Chat → Image Uploader** and sign in with Twir or configure a custom multipart
upload endpoint. You can also import a Chatterino, Leafyrino, or compatible ShareX configuration.
Paste a copied image with **Ctrl+V** or **Cmd+V** in the composer. TwirChat asks before uploading
by default and inserts the resulting link in your draft.

For a custom host, enter the multipart POST endpoint and file field. Add extra headers one per
line, or separate them with semicolons. If the server responds with JSON, use a template such as
`{data.images.0.url}` for **Image link**. Leave it blank for a plain URL response. You can use the
same template syntax for **Deletion link** and copy that link from the upload result.

### Plugins

Install extensions from a local manifest or HTTPS URL in **Settings → Plugins**. The
[plugin guide](docs/plugins.md) covers StreamX, custom commands, chat events, and channel
transports.

## Resource usage

Measured on Linux with a local `/proc`-based monitor script against a running `twirchat` desktop
process (12 logical CPU cores, 10s, 1s interval, child processes included, PSS memory):

| Metric                    | Average    | Maximum    |
| ------------------------- | ---------- | ---------- |
| CPU (machine utilization) | 0.58%      | 0.75%      |
| CPU (logical core equiv.) | 7.00%      | 9.00%      |
| RAM (PSS)                 | 350.57 MiB | 351.11 MiB |
| Processes                 | 5.00       | 5          |

This is a point-in-time idle/process snapshot, not a chat load benchmark. See
[docs/benchmarks/README.md](docs/benchmarks/README.md) for historical benchmark methodology and reports.

## Installation and updates

Download the package for your platform and `SHA256SUMS` from the
[latest release](https://github.com/Satont/twirchat/releases/latest). Compare the package's SHA-256
checksum with its entry before running it.

| Platform            | Package and requirements                                                                                                                                                                                                                                                                                |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Linux x64           | AUR [`twirchat-bin`](https://aur.archlinux.org/pkgbase/twirchat-bin) (Arch Linux), AppImage (`chmod +x` and run; self-updating via Velopack), Arch `.pkg.tar.zst` (`pacman`), or portable `.tar.gz`. Requires glibc 2.35+ (CPU-rendered; no GPU/Vulkan required; FUSE 2 only needed to mount AppImage). |
| Windows x64         | Run the Setup `.exe`. Use `Get-FileHash -Algorithm SHA256 <file>` to check it in PowerShell.                                                                                                                                                                                                            |
| macOS Apple Silicon | Run the `.pkg` or install `TwirChat.app` from the archive. Requires macOS 13+ on Apple Silicon (arm64). Check with `shasum -a 256 <file>`.                                                                                                                                                              |

### Arch Linux (AUR)

Install [`twirchat-bin`](https://aur.archlinux.org/pkgbase/twirchat-bin) from the AUR using your
preferred AUR helper:

```bash
yay -S twirchat-bin
# or
paru -S twirchat-bin
```

Subsequent system updates (`yay -Syu` / `paru -Syu`) upgrade `twirchat-bin` automatically whenever a
new stable release is published. For `makepkg`, prebuilt `.pkg.tar.zst`, portable `.tar.gz`, and
migrating from AppImage, see the [Arch Linux install and update guide](docs/arch-linux.md).

### Checksums and updates

On Linux, run `sha256sum --check --ignore-missing SHA256SUMS` in the download directory. The
[Linux install script](scripts/install-linux.sh) checks the AppImage and adds a launcher to your
application menu.

Packaged Velopack builds (AppImage, Windows `.exe`, macOS `.pkg`) can download updates in the app
and apply them on restart. Keep the Linux AppImage in a writable directory for updates. Arch
(AUR / `.pkg.tar.zst`) and portable `.tar.gz` builds update outside the app via your AUR helper,
`pacman`, or by replacing the extracted files. If you're switching from the old desktop
distribution, back up `~/.twirchat` and install the current package manually once. See the
[release guide](docs/releasing.md#install-and-update) for package signing and update details.

### Diagnostic logs

Release builds save diagnostic logs locally as `twirchat-*.log` files. TwirChat starts a fresh file
on launch and rotates at 5 MiB, retaining the five newest files. If an account disconnects, the
latest log can show whether authorization ended, a refresh failed, or an account was removed.

| Platform | Log directory                                                     |
| -------- | ----------------------------------------------------------------- |
| Linux    | `$XDG_STATE_HOME/twirchat/logs` or `~/.local/state/twirchat/logs` |
| Windows  | `%LOCALAPPDATA%\TwirChat\logs`                                    |
| macOS    | `~/Library/Logs/TwirChat`                                         |

## Comparison with Chatterino

TwirChat is built for people who follow or manage chats across several streaming platforms, not only
Twitch. The table below highlights the main product differences from
[Chatterino 2](https://chatterino.com/), a popular native Twitch chat client.

| Area               | TwirChat                                                                       | Chatterino 2                           |
| ------------------ | ------------------------------------------------------------------------------ | -------------------------------------- |
| Platforms          | Twitch, YouTube, Kick, VK Play Live                                            | Twitch                                 |
| Workspace          | Tabs and movable split panes                                                   | Multiple chats side-by-side in one tab |
| Accounts           | Save accounts and choose the sender per pane                                   | Multiple Twitch accounts               |
| Third-party emotes | 7TV, BetterTTV, FrankerFaceZ, emote favorites, 7TV name paints                 | 7TV, BetterTTV, FrankerFaceZ           |
| Moderation         | Message deletion, timeouts, bans; Twitch AutoMod review; Kick moderation tools | Twitch moderation tools                |
| Donations          | DonationAlerts and DonatePay alerts in chat                                    | No built-in donation feed              |
| OBS                | OBS Remote over WebSocket and a local browser overlay                          | Streamer mode while OBS is running     |
| Translation        | Translate individual messages or enable automatic translation                  | No built-in translation                |
| Plugins            | Local or remote plugin packages, custom commands, and channel transports       | No built-in plugin platform            |
| Image uploads      | Clipboard image upload with Twir, custom, or ShareX-compatible configuration   | No built-in clipboard image uploader   |

## Development and self-hosting

- [Architecture map](docs/architecture.md) for runtime boundaries, state ownership, and the
  refactoring backlog.
- [Build and release guide](docs/releasing.md) for desktop builds, release packaging, and deploying
  the backend with Docker Compose and PostgreSQL.
- [Backend documentation](packages/backend/README.md) for configuration and local development.
- [Chat benchmarks](docs/benchmarks/README.md) for reproducing desktop CPU, GPU, and memory
  measurements.
