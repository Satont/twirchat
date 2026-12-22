# TwirChat native chat resource benchmark

CPU: Intel(R) Xeon(R) CPU E5-2697A v4 @ 2.60GHz (32 logical CPUs). Linux 7.3.8-1-cachyos; Bun 1.5.0.
React mode: development, verified against the loaded React, JSX runtime and reconciler modules. This runs native application source, not a compiled release binary. Compare algorithm changes only within the same mode.
Source commit cbd7d33ddee7eab1c658c469afbb740f5ab1cff4; dirty tree SHA-256 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855; runtime inputs SHA-256 deff0b5a32e14e6b545b725305cec5731ccbe36c342d4234cddffdf3807db83b (856 files). Input hashes are verified before and after every case.
GPU clients: nvidia-nvml 0000:03:00.0

Each scenario uses a fresh Bun process, private profile and isolated weston display, 1200×800 window. Channels hold 200 messages before warmup. Total message rate is distributed evenly across channels; only the specified panes are visible. Text-only compact chat; avatars and provider cosmetics disabled. No forced GC.

Warmup 3s; measurement 12s; drain 2s. CPU 100% = one logical core. RAM is process RSS, including native allocations. GPU is NVML per-process SM utilization sampled at 1 Hz (integer percent), showing the busiest device; its PCI ID is in CSV. It is not DRM graphics-engine time and is not overall device utilization. NVIDIA hardware rendering is restricted to its Vulkan adapter; the VRAM column is process framebuffer memory reported by NVML. n/a means unavailable.

This measures DesktopEvents → real batched stores, similarity path and native ChatView rendering. Process CPU also includes the in-process synthetic message generator and metrics sampler; the isolated display compositor is a separate process. It excludes platform network sockets, protocol parsing, provider enrichment and SQLite chat logging. The host is shared with normal work; clocks and scheduling are not isolated. A generator that falls behind skips excess work instead of accumulating unbounded catch-up; both offered and processed counts are retained in JSON/CSV. React commits are not presented as FPS.

The process RSS safety bound is 2 GiB. A case reaching it stops gracefully and records its actual shorter measurement duration; such rows are marked STOPPED and are not full-duration throughput results.
User Timing measure entries are counted once after CPU, RSS and GPU measurement ends. This diagnostic does not clear entries or change instrumentation. Counts include warmup and are recorded in JSON/CSV.

| Channels | Panes | Target total msg/s | Actual msg/s | CPU % | GPU gfx max-device % | RSS median MiB | RSS peak MiB | VRAM sum MiB | Lag p95 ms | Outcome |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|:---|
| 1 | 1 | 0 | 0.0 | 3.2 | 0.0 | 357.3 | 357.8 | 83.0 | 0.1 | completed |
| 1 | 1 | 100 | 99.7 | 68.2 | 0.0 | 458.9 | 489.1 | 83.0 | 10.7 | completed |
| 1 | 1 | 1000 | 994.2 | 86.1 | 1.1 | 485.1 | 528.7 | 83.0 | 18.0 | completed |
| 1 | 1 | 5000 | 4989.2 | 89.6 | 1.2 | 494.1 | 546.6 | 83.0 | 18.6 | completed |
| 10 | 1 | 0 | 0.0 | 3.3 | 0.0 | 362.6 | 362.9 | 83.0 | 0.1 | completed |
| 10 | 1 | 100 | 99.5 | 52.2 | 3.1 | 431.2 | 457.7 | 83.0 | 2.6 | completed |
| 10 | 1 | 1000 | 997.5 | 69.7 | 4.9 | 463.7 | 502.8 | 83.0 | 10.2 | completed |
| 10 | 1 | 5000 | 4971.3 | 86.3 | 0.0 | 499.6 | 543.7 | 83.0 | 15.9 | completed |
| 50 | 1 | 0 | 0.0 | 3.5 | 0.0 | 374.4 | 375.1 | 83.0 | 0.1 | completed |
| 50 | 1 | 100 | 99.8 | 15.6 | 0.0 | 398.6 | 404.0 | 83.0 | 0.2 | completed |
| 50 | 1 | 1000 | 993.5 | 69.1 | 13.7 | 478.8 | 517.0 | 83.0 | 5.6 | completed |
| 50 | 1 | 5000 | 4988.4 | 76.7 | 1.2 | 492.8 | 522.1 | 83.0 | 10.5 | completed |
| 50 | 4 | 1000 | 997.1 | 125.7 | 0.0 | 644.6 | 713.7 | 83.0 | 21.7 | completed |
| 50 | 4 | 5000 | 4965.2 | 144.5 | 14.8 | 677.0 | 768.7 | 83.0 | 26.7 | completed |
| 100 | 4 | 5000 | 4997.5 | 135.3 | 10.9 | 658.2 | 784.1 | 83.0 | 24.2 | completed |

Raw per-case JSON, 250ms samples and runtime logs are beside this report. Xvfb runs also include screenshots. Private profile/runtime/framebuffer files are removed after cases; all test processes and displays are closed.

GPU methodology: NVIDIA NVML per-process utilization via `nvidia-smi pmon` (1 Hz samples) and framebuffer memory. NVIDIA proprietary drivers do not expose per-process DRM fdinfo engine counters, so these GPU values are not directly comparable to DRM graphics-engine time.
