# TwirChat native chat resource benchmark

CPU: Intel(R) Xeon(R) CPU E5-2697A v4 @ 2.60GHz (32 logical CPUs). Linux 7.3.8-1-cachyos; Bun 1.5.0.
React mode: development, verified against the loaded React, JSX runtime and reconciler modules. This runs native application source, not a compiled release binary. Compare algorithm changes only within the same mode.
Source commit 1263919c97a9ecd5ffafc48e29955de82bd66e6d; dirty tree SHA-256 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855; runtime inputs SHA-256 85978000d40e6f5029b22145ade5a6b5edbc08c516ba21cc8f9f631e7bc730e7 (856 files). Input hashes are verified before and after every case.
GPU clients: nvidia-nvml 0000:03:00.0

Each scenario uses a fresh Bun process, private profile and isolated weston display, 1200×800 window. Channels hold 200 messages before warmup. Total message rate is distributed evenly across channels; only the specified panes are visible. Text-only compact chat; avatars and provider cosmetics disabled. No forced GC.

Warmup 3s; measurement 12s; drain 2s. CPU 100% = one logical core. RAM is process RSS, including native allocations. GPU is NVML per-process SM utilization sampled at 1 Hz (integer percent), showing the busiest device; its PCI ID is in CSV. It is not DRM graphics-engine time and is not overall device utilization. NVIDIA hardware rendering is restricted to its Vulkan adapter; the VRAM column is process framebuffer memory reported by NVML. n/a means unavailable.

This measures DesktopEvents → real batched stores, similarity path and native ChatView rendering. Process CPU also includes the in-process synthetic message generator and metrics sampler; the isolated display compositor is a separate process. It excludes platform network sockets, protocol parsing, provider enrichment and SQLite chat logging. The host is shared with normal work; clocks and scheduling are not isolated. A generator that falls behind skips excess work instead of accumulating unbounded catch-up; both offered and processed counts are retained in JSON/CSV. React commits are not presented as FPS.

The process RSS safety bound is 2 GiB. A case reaching it stops gracefully and records its actual shorter measurement duration; such rows are marked STOPPED and are not full-duration throughput results.
User Timing measure entries are counted once after CPU, RSS and GPU measurement ends. This diagnostic does not clear entries or change instrumentation. Counts include warmup and are recorded in JSON/CSV.

| Channels | Panes | Target total msg/s | Actual msg/s | CPU % | GPU gfx max-device % | RSS median MiB | RSS peak MiB | VRAM sum MiB | Lag p95 ms | Outcome |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|:---|
| 1 | 1 | 0 | 0.0 | 3.2 | 0.0 | 358.4 | 358.9 | 83.0 | 0.1 | completed |
| 1 | 1 | 100 | 99.8 | 68.8 | 0.0 | 456.4 | 492.8 | 83.0 | 11.2 | completed |
| 1 | 1 | 1000 | 997.0 | 85.4 | 6.3 | 483.1 | 530.2 | 83.0 | 17.6 | completed |
| 1 | 1 | 5000 | 4972.8 | 89.0 | 4.6 | 501.9 | 550.2 | 83.0 | 17.8 | completed |
| 10 | 1 | 0 | 0.0 | 3.2 | 0.0 | 362.3 | 362.8 | 83.0 | 0.1 | completed |
| 10 | 1 | 100 | 99.6 | 50.7 | 0.0 | 427.4 | 454.1 | 83.0 | 4.5 | completed |
| 10 | 1 | 1000 | 997.4 | 70.1 | 1.6 | 458.1 | 494.8 | 83.0 | 9.7 | completed |
| 10 | 1 | 5000 | 4997.8 | 89.8 | 0.0 | 492.2 | 546.6 | 83.0 | 16.0 | completed |
| 50 | 1 | 0 | 0.0 | 3.8 | 0.0 | 375.3 | 375.6 | 83.0 | 0.1 | completed |
| 50 | 1 | 100 | 99.8 | 15.8 | 0.0 | 395.8 | 400.6 | 83.0 | 0.1 | completed |
| 50 | 1 | 1000 | 994.0 | 70.5 | 4.4 | 478.0 | 530.6 | 83.0 | 6.6 | completed |
| 50 | 1 | 5000 | 4988.4 | 75.8 | 0.0 | 498.1 | 531.4 | 83.0 | 10.2 | completed |
| 50 | 4 | 1000 | 995.7 | 126.6 | 3.4 | 640.1 | 710.4 | 83.0 | 21.5 | completed |
| 50 | 4 | 5000 | 4962.0 | 143.0 | 0.0 | 665.4 | 792.7 | 83.0 | 24.3 | completed |
| 100 | 4 | 5000 | 4985.2 | 136.9 | 0.0 | 653.5 | 775.8 | 83.0 | 25.9 | completed |

Raw per-case JSON, 250ms samples and runtime logs are beside this report. Xvfb runs also include screenshots. Private profile/runtime/framebuffer files are removed after cases; all test processes and displays are closed.

GPU methodology: NVIDIA NVML per-process utilization via `nvidia-smi pmon` (1 Hz samples) and framebuffer memory. NVIDIA proprietary drivers do not expose per-process DRM fdinfo engine counters, so these GPU values are not directly comparable to DRM graphics-engine time.
