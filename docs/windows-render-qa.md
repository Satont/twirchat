# Windows render and titlebar verification

TwirChat renders a custom theme-aware top bar on Windows using GPUI's frameless
client area (`titlebarTransparent: true`) and native `WindowControlArea` hitboxes
(`Drag`, `Min`, `Max`, `Close`). Because Windows uses Direct3D 11 / DirectComposition
and Win32 `WM_NCCALCSIZE` / `WM_NCHITTEST`, rendering and window chrome are verified
in two complementary layers.

## 1. Real Windows DirectX & Win32 QA (CI and local Windows)

[qa-windows-render.tsx](../packages/desktop/scripts/qa-windows-render.tsx) and
[qa-windows-win32.ps1](../packages/desktop/scripts/qa-windows-win32.ps1) run on the
actual Windows host (including GitHub Actions `windows-2025` runners using Microsoft
Basic Render Driver / WARP) via:

```sh
bun run --cwd packages/desktop qa:windows-render
```

With a compiled release binary:

```sh
bun packages/desktop/scripts/qa-windows-render.tsx --output ./windows-render-qa --executable /abs/path/to/twirchat.exe
```

What it verifies:

1. **Frameless non-client area (`WM_NCCALCSIZE`)**: asserts `topInset === 0` (the
   Win32 client origin sits at the top edge of the window instead of leaving the
   default system titlebar).
2. **Live Win32 `WM_NCHITTEST`**: moves the pointer and sends `WM_NCHITTEST` to the
   live `HWND` at each painted region:
   - Drag bar -> `HTCAPTION`
   - Minimize -> `HTMINBUTTON`
   - Maximize / Restore -> `HTMAXBUTTON` (enabling Windows 11 Snap Layouts)
   - Close -> `HTCLOSE`
   - Navigation buttons and channel tabs -> `HTCLIENT`
   - Top resize border -> `HTTOP`
3. **Maximize / Restore state sync**: transitions `windowed` -> `maximized` ->
   `windowed`, verifying Win32 `IsZoomed` and that the caption button toggles between
   `Maximize` and `Restore`.
4. **Real DirectX screenshots and pixel verification**: captures PNG screenshots via
   `PrintWindow(..., PW_RENDERFULLCONTENT)` (with `CopyFromScreen` fallback) for
   Dark theme, Light theme, Maximized state, Secondary window, and the compiled
   `twirchat.exe`. Each frame is decoded with `sharp` and checked for non-blank
   painted content and top-bar pixels matching the active theme's `navBg`.

In [desktop-build.yml](../.github/workflows/desktop-build.yml), this suite runs on
every PR and build on `windows-2025`, uploading `windows-render-qa-win-x64`
(all PNG screenshots + `windows-render-report.json`) for direct visual inspection:

```sh
gh run download <run-id> -n windows-render-qa-win-x64 -D /tmp/windows-render-qa
```

## 2. Fast local Linux visual preview (`qa:gui`)

When iterating on top bar layout or styling on Linux, run:

```sh
bun run --cwd packages/desktop qa:windows-chrome
```

This runs [qa-windows-chrome-preview.tsx](../packages/desktop/scripts/qa-windows-chrome-preview.tsx)
inside the isolated `qa:gui` display with `TWIRCHAT_WINDOW_CHROME=windows`, verifying
caption button dimensions (`46×36`), right-edge alignment, zero tab overlap when tabs
wrap in narrow windows, and secondary `WindowTitleBar` rendering, while saving PNG
screenshots for inspection.
