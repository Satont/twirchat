# Windows custom titlebar and native window control areas

Native version `0.11.0-twirchat.31` adds `setWindowControlArea` backed by an inline
`Option<gpui::WindowControlArea>` field on `RetainedElement` (occupying existing alignment
padding next to `auto_focus`, with zero per-element map lookup in `build_host_container`
and zero extra cleanup in `destroy_element_recursive`), emits `windowBoundsChange` on
element 0 only when window mode transitions, updates GPUI's window-control hit test to
evaluate live cursor coordinates in reverse paint order, and fixes `gpui_windows::zoom()`
to toggle between `SW_MAXIMIZE` and `SW_NORMAL`.

## Production comparison

Six alternating pairs of fresh 30-second production runs (`main` vs PR default chrome)
plus three fresh 30-second production runs with custom Windows chrome explicitly mounted
(`TWIRCHAT_WINDOW_CHROME=windows`). All runs used Linux 7.3.8-1-cachyos, Bun 1.5.0,
isolated hardware-backed Weston, Ryzen 7 9800X3D and Radeon RX 7800 XT. Each 1200×800
window ran four visible panes, 50 channels, 200 retained messages per channel and 5,000
offered messages/s after a 3-second warmup. The runner verified production React, JSX
runtime and reconciler modules on every run. Values are medians (min–max); memory is in
MiB and event-loop lag is in milliseconds.

| Version | Runs | Actual msg/s | CPU % | Median RSS | Peak RSS | Peak JS heap | Lag p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Main (`45a46574`) | 6 | 4992.61 (4990.68–4993.71) | 36.63 (36.05–37.23) | 335.59 (328.27–337.05) | 380.90 (376.78–399.32) | 90.61 (87.51–101.33) | 1.19 (0.76–1.25) |
| PR default (`081651ef`) | 6 | 4993.46 (4990.18–4994.18) | 36.86 (36.15–37.48) | 340.51 (338.00–345.28) | 401.29 (382.68–425.12) | 99.10 (86.65–112.17) | 0.95 (0.76–1.25) |
| PR Windows chrome (`TWIRCHAT_WINDOW_CHROME=windows`, separate workload) | 3 | 4995.61 (4991.88–4996.15) | 37.42 (37.23–37.54) | 337.29 (337.21–337.92) | 395.44 (387.45–401.84) | 89.37 (88.22–93.84) | 0.99 (0.74–1.32) |

- Every run preserved at least 99.80% of offered load (lowest: 4990.18 msg/s).
- Across all 6 alternating pairs, PR default changed median CPU by `+0.62%` and median RSS
  by `+1.47%`. Series 1 had one GC-timing peak RSS outlier (`425.12 MiB`, JS heap
  `112.17 MiB`), pushing combined peak RSS to `+5.35%`; the 3-pair follow-up series
  measured `+0.49%` CPU, `+1.77%` median RSS, and `+4.17%` peak RSS (`398.50` vs `382.56 MiB`).
- With the custom Windows titlebar, drag region, and caption controls actively mounted
  (`TWIRCHAT_WINDOW_CHROME=windows`), median CPU changed by `+2.16%`, median RSS by
  `+0.51%`, peak RSS by `+3.82%`, and peak JS heap by `-1.37%` relative to `main`.
- The generator shares the application's event loop, so this is a workload comparison
  rather than proof of maximum external throughput.

## Source and native provenance

| Version | Git revision | Native version and patch digest | Native SHA-256 | Runtime input SHA-256 |
| --- | --- | --- | --- | --- |
| Main | `45a46574cf4f1513eae09a4612fedf198cde3bb9` | `0.11.0-twirchat.30 / 335fcf80aa91f8e2` | `a01cc69a00cf587ccb071005108da457a0badd8909178d0e04b64d9acd110f9f` | `0357b53b2749ec5b369aeb21cb9909d8eb04e891079166cb904477c023a9b923` |
| Candidate | `081651ef8a6921eff2117ec3ccf6298d188dcf54` | `0.11.0-twirchat.31 / 6c822094f478d421` | `ef3c5ccfb81a5335e2b678ee44463a96653d778f97e11c21b96673fb6aaa59cf` | `e379f1ec5820efdc446312a7e9dda062333a6358a34273490689686e9f207a27` |

## Default development matrix

The same candidate source and native artifact completed all 15 default development
scenarios (12-second measurement after 3-second warmup, 2-second drain, 1200×800).

| Channels | Panes | Offered msg/s | Actual msg/s | CPU % | Median RSS | Peak RSS | Peak JS heap | Lag p95 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | 0 | 0.0 | 0.8 | 227.2 | 227.6 | 23.0 | 0.1 |
| 1 | 1 | 100 | 99.7 | 18.0 | 329.2 | 389.3 | 76.1 | 0.6 |
| 1 | 1 | 1000 | 997.3 | 24.1 | 326.2 | 363.4 | 58.4 | 1.7 |
| 1 | 1 | 5000 | 4994.9 | 25.6 | 334.5 | 392.2 | 64.7 | 0.9 |
| 10 | 1 | 0 | 0.0 | 0.9 | 232.4 | 232.9 | 24.6 | 0.1 |
| 10 | 1 | 100 | 99.7 | 12.6 | 293.4 | 317.4 | 49.5 | 0.1 |
| 10 | 1 | 1000 | 997.0 | 19.4 | 323.3 | 363.9 | 62.5 | 0.4 |
| 10 | 1 | 5000 | 4991.2 | 25.0 | 335.4 | 397.6 | 66.9 | 1.1 |
| 50 | 1 | 0 | 0.0 | 1.0 | 241.9 | 242.4 | 31.0 | 0.1 |
| 50 | 1 | 100 | 99.6 | 4.1 | 262.0 | 265.4 | 38.3 | 0.1 |
| 50 | 1 | 1000 | 997.7 | 18.9 | 338.4 | 380.9 | 76.5 | 0.1 |
| 50 | 1 | 5000 | 4990.8 | 21.0 | 342.8 | 363.4 | 69.1 | 0.9 |
| 50 | 4 | 1000 | 998.2 | 42.5 | 476.2 | 547.1 | 101.5 | 2.5 |
| 50 | 4 | 5000 | 4987.9 | 46.5 | 495.7 | 589.7 | 116.9 | 5.6 |
| 100 | 4 | 5000 | 4978.0 | 44.2 | 501.5 | 612.9 | 106.1 | 3.4 |

## Windows and Linux visual verification

- **Windows (`windows-2025` CI, run `50572051798`)**: `qa-windows-render.tsx` verified
  `topInset === 0`, live Win32 `WM_NCHITTEST` (`HTCAPTION`, `HTMINBUTTON`, `HTMAXBUTTON`,
  `HTCLOSE`, `HTCLIENT` on nav/tab controls, `HTTOP` on top resize edge, and maximized
  Fitts's law `HTCLOSE` at `y=1`), maximize/restore mode synchronization, secondary window
  `WindowTitleBar`, and the compiled `twirchat.exe` executable. All five `PrintWindow`
  DirectX captures matched the active theme `navBg` with `topBarColorDistance === 0`.
- **Linux (`qa:windows-chrome` + `qa:windows`)**: Isolated headless preview passed across
  Dark, Light, narrow wrapped tabs, and secondary window views; multi-window lifecycle
  smoke passed on the rebuilt `0.11.0-twirchat.31` native addon.
