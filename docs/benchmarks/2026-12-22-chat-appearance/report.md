# Chat appearance controls and Chatterino imports

This change adds Normal/Compact tab density, extends wrapped tab rows except the last, retries
incomplete wrapped-tab geometry snapshots, adds the feed source indicator modes, preserves alpha
and resolves `.json` theme names during Chatterino-family imports, imports conflicting hotkeys
disabled with a warning, and makes the moderation toggle a configurable pane-header action.

## Performance gate

The production target is 50 channels, four panes, 5,000 total offered messages/s and 200 retained
messages per channel, measured with production React/JSX/reconciler verification. Three fresh
processes per revision ran in alternating order: baseline 1, candidate 1, baseline 2, candidate 2,
baseline 3, candidate 3. Every run completed and preserved at least 99% of the offered rate
(4,988.73–4,995.44 messages/s). No median CPU or RSS regression exceeded 5%.

| Run | Actual msg/s | CPU % | RSS median MiB | RSS peak MiB | Heap peak MiB | Lag p95 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline 1 | 4990.27 | 115.95 | 497.40 | 551.15 | 106.78 | 15.05 |
| Baseline 2 | 4993.79 | 116.12 | 493.27 | 546.16 | 116.24 | 15.62 |
| Baseline 3 | 4989.87 | 115.77 | 506.73 | 556.29 | 124.83 | 14.37 |
| Candidate 1 | 4994.24 | 115.77 | 505.16 | 556.48 | 118.66 | 14.83 |
| Candidate 2 | 4988.73 | 116.19 | 498.58 | 558.75 | 107.86 | 15.28 |
| Candidate 3 | 4995.44 | 116.21 | 502.64 | 551.22 | 116.32 | 15.05 |

| Metric | Baseline median (range) | Candidate median (range) | Median change |
| --- | ---: | ---: | ---: |
| Rate | 4990.27 (4989.87–4993.79) | 4994.24 (4988.73–4995.44) | +0.08% |
| CPU % | 115.95 (115.77–116.12) | 116.19 (115.77–116.21) | +0.21% |
| RSS median MiB | 497.40 (493.27–506.73) | 502.64 (498.58–505.16) | +1.05% |
| RSS peak MiB | 551.15 (546.16–556.29) | 556.48 (551.22–558.75) | +0.97% |
| JS heap peak MiB | 116.24 (106.78–124.83) | 116.33 (107.86–118.66) | +0.07% |
| Lag p95 ms | 15.05 (14.37–15.62) | 15.05 (14.83–15.28) | -0.01% |

CPU 100% means one logical core. Raw results, samples and per-case logs were kept on the
measurement host outside the repository.

## Development matrix

All 15 default scenarios completed in development mode with 3 s warmup, 12 s measurement and 2 s
drain. The standard chat benchmark mounts `ChatView` directly; it does not mount the tab bar or
open the appearance dialog. Avatars and provider cosmetics remain disabled in the text-only
compact workload.

| Case | Rate (before → after) | CPU % | RSS median MiB | RSS peak MiB | JS heap peak MiB | Lag p95 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| c1-r0-p1 | 0.00 → 0.00 | 3.17 → 3.18 | 358.41 → 357.27 | 358.90 → 357.77 | 23.17 → 23.26 | 0.12 → 0.13 |
| c1-r100-p1 | 99.76 → 99.75 | 68.85 → 68.17 | 456.37 → 458.91 | 492.78 → 489.11 | 56.70 → 56.65 | 11.24 → 10.69 |
| c1-r1000-p1 | 996.99 → 994.15 | 85.41 → 86.07 | 483.12 → 485.13 | 530.25 → 528.70 | 75.76 → 67.46 | 17.62 → 17.98 |
| c1-r5000-p1 | 4972.83 → 4989.16 | 88.96 → 89.58 | 501.86 → 494.05 | 550.18 → 546.60 | 75.21 → 74.57 | 17.79 → 18.59 |
| c10-r0-p1 | 0.00 → 0.00 | 3.24 → 3.32 | 362.29 → 362.65 | 362.81 → 362.91 | 24.66 → 24.73 | 0.12 → 0.13 |
| c10-r100-p1 | 99.58 → 99.50 | 50.67 → 52.20 | 427.43 → 431.19 | 454.13 → 457.75 | 47.00 → 47.25 | 4.54 → 2.64 |
| c10-r1000-p1 | 997.40 → 997.48 | 70.09 → 69.74 | 458.15 → 463.74 | 494.85 → 502.82 | 52.26 → 64.57 | 9.70 → 10.19 |
| c10-r5000-p1 | 4997.79 → 4971.25 | 89.83 → 86.35 | 492.17 → 499.64 | 546.55 → 543.74 | 71.28 → 82.13 | 16.05 → 15.93 |
| c50-r0-p1 | 0.00 → 0.00 | 3.83 → 3.55 | 375.34 → 374.44 | 375.59 → 375.08 | 31.14 → 31.20 | 0.13 → 0.13 |
| c50-r100-p1 | 99.83 → 99.83 | 15.80 → 15.55 | 395.77 → 398.62 | 400.56 → 403.97 | 38.13 → 38.55 | 0.15 → 0.15 |
| c50-r1000-p1 | 993.98 → 993.48 | 70.46 → 69.08 | 477.99 → 478.78 | 530.58 → 516.96 | 82.02 → 72.83 | 6.60 → 5.58 |
| c50-r5000-p1 | 4988.44 → 4988.42 | 75.83 → 76.67 | 498.14 → 492.82 | 531.39 → 522.11 | 96.80 → 85.18 | 10.20 → 10.45 |
| c50-r1000-p4 | 995.73 → 997.12 | 126.65 → 125.70 | 640.08 → 644.60 | 710.43 → 713.73 | 104.04 → 107.25 | 21.52 → 21.70 |
| c50-r5000-p4 | 4962.04 → 4965.18 | 143.04 → 144.55 | 665.41 → 677.02 | 792.66 → 768.67 | 125.31 → 115.01 | 24.35 → 26.71 |
| c100-r5000-p4 | 4985.16 → 4997.47 | 136.92 → 135.35 | 653.46 → 658.19 | 775.77 → 784.05 | 132.16 → 119.07 | 25.90 → 24.25 |

No development matrix CPU or RSS median/peak change exceeded 5%. Single-run heap and lag
fluctuations above 5% appeared in both directions (for example `c10-r1000-p1` heap 52.26 → 64.57
MiB and `c50-r5000-p4` lag p95 24.35 → 26.71 ms); they did not reproduce in the three production
runs, where median lag p95 was unchanged. These shared-host samples do not establish a uniform
speedup or a long-session memory bound.

## GPU measurement and NVIDIA harness

The previous attempt refused to report hardware results because NVIDIA proprietary drivers do not
expose per-process DRM fdinfo engine counters and the isolated Weston session fell back to
llvmpipe. The benchmark harness now:

- binds `nvidiactl`, `nvidia0` and `nvidia-modeset` in the private `bwrap` sandbox so headless
  Weston and GPUIX select the NVIDIA Vulkan adapter instead of llvmpipe (no DRM display card,
  virtual terminal or host display socket is exposed);
- restricts the benchmark's Vulkan loader to the NVIDIA ICD and verifies that the process has a
  live NVML framebuffer allocation;
- records NVIDIA GPU statistics with `nvidia-smi pmon` (NVML per-process SM utilization sampled at
  1 Hz and process framebuffer memory) when DRM fdinfo engine counters are unavailable.

GPU values in these runs are NVML SM utilization, not DRM graphics-engine time, and are not
directly comparable to the historical AMDGPU reports. NVML's integer 1 Hz samples report 0% for
low GPU workloads; hardware rendering is still verified by the active NVIDIA Vulkan adapter and
the ~83 MiB process VRAM allocation. `hardwareGpuCountersAvailable` is `true` for every case.
The generated runner reports recorded the NVML methodology in their output.

## Provenance and verification

- Baseline: `origin/main` app source at `55b84b46762a929c44f7545a9e3a31218e2b02cc` plus the same
  NVIDIA benchmark harness commit; measured tree commit
  `1263919c97a9ecd5ffafc48e29955de82bd66e6d`, runtime input SHA-256
  `85978000d40e6f5029b22145ade5a6b5edbc08c516ba21cc8f9f631e7bc730e7` (856 files).
- Candidate: PR branch `feat/tab-layout-options` at
  `cbd7d33ddee7eab1c658c469afbb740f5ab1cff4` (includes the benchmark harness and CI fix); runtime
  input SHA-256 `deff0b5a32e14e6b545b725305cec5731ccbe36c342d4234cddffdf3807db83b` (856 files).
- Both: Intel Xeon E5-2697A v4 (32 logical CPUs), NVIDIA GeForce RTX 5060 (driver 620.85.02),
  Linux 7.3.8-1-cachyos, Bun 1.5.0, private headless Weston, 1200×800 window, 200 retained
  messages/channel, 3 s warmup, 2 s drain. Native `0.11.0-twirchat.32`, API 3, SHA-256
  `dbc1d74301bb97005a36604ae55b2511b5f537aceb3fca9b18f9b8a2a7b332f8` (57,394,656 bytes), identical
  in both trees.
- The runner checked runtime input hashes before and after every case. Sources and native bytes
  stayed frozen; no builds, tests, profilers or other app fixtures ran concurrently with the
  resource measurements. TwirChat was closed during the runs; the host otherwise remained shared
  with normal work.
- `bun run check` and `bun run test` passed after the changes (desktop suite: 1,758 passed,
  14 skipped, 0 failed). The isolated `qa:chat-header` fixture passed with private Xvfb,
  covering the moderation toggle pinned in the header, its appearance-dialog entry, its fallback
  in the ⋯ menu when unpinned, and restoration when pinned again.
- The Codex review finding on incomplete painted-tab measurements is addressed by retrying
  unavailable bounds in `ChannelTabBar`; the CI `Detect changes` failure was fixed by keeping base
  branch history when fetching `origin/main`.
- Later review fixes changed `ChannelTabBar` to use `onLayout` bounds, preserved opaque imported
  header colors, clarified the moderation menu action label, fixed Russian copy, parsed
  `nvidia-smi pmon` columns from its header and stopped `pmon` early on aborted runs, and removed
  raw benchmark/screenshot dumps from the repository. These do not alter the measured ChatView
  workload; focused `qa:chat-header`, `qa-tab-counts` and `qa:add-channel-tooltip` passed after
  the fixes. The provenance above records the frozen benchmark state.

```sh
bun run --cwd packages/desktop bench:chat
bun run --cwd packages/desktop bench:chat --scenario c50-r5000-p4 --mode production --duration 30
```
