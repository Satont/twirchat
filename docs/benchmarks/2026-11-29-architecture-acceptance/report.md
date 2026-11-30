# Architecture refactor acceptance — PR #285

**Pass for the measured workload.** Across 108 completed runs, the lowest measured rate in a loaded case was 99.27% of the offered rate, and every generated message was processed by the end of the drain period. In production and in the longer development retests, no CPU or RSS increase above 5% persisted.

## Provenance

- Baseline: `f18f73bf1b013d5c58382ceb39b8215614cf5f9c`; 678 inputs, source SHA-256 `7275f6f57d9b93adb7e4c0834275a7ba9d7902687b8bae1eab0a32b241199057`.
- Candidate: `88bacdedc5ab95c80a78991ede53abea8351877a`; 703 inputs, source SHA-256 `3864bcc624f8d39a8e39df63866fc3c1204225588bef2fe65b01ef423cf916ad`.
- Clean isolated checkouts, Bun 1.4.4, Linux 7.3.6-1-cachyos, Ryzen 7 9800X3D, Radeon RX 7800 XT, isolated headless Weston 15.0.1. Both used the same native addon SHA-256 `ae97bab7d71bb610e4fb93aa7cccdf247d9d88f8b9495fdc5ed25fa961d93b22`.
- Both revisions use their checked-in benchmark runner. The case harness import paths and post-measurement shutdown changed; workload and measurement code did not. Each case verifies React mode, input hashes and painted output. 1200×800, 200 retained messages per channel, 3 s warmup, 2 s drain.
- Runs were serial. Follow-up pairs alternated which revision ran first. The first production launch failed before measurement because its Wayland socket path exceeded 108 bytes; both revisions then used equally short output paths.

## Production target

Six fresh 30 s runs per revision, in two series of three pairs. 50 channels, four panes, 5,000 offered messages/s. Values are median (min–max). CPU 100% is one logical core.

| Metric | Main | PR | Delta |
| --- | ---: | ---: | ---: |
| Rate (msg/s) | 4992.45 (4973.14–4996.68) | 4991.08 (4986.81–4996.91) | -0.03% |
| CPU (%) | 59.39 (56.50–67.25) | 60.36 (55.48–66.64) | +1.64% |
| Median RSS (MiB) | 387.04 (383.84–395.62) | 388.34 (377.43–400.42) | +0.34% |
| Peak RSS (MiB) | 483.34 (456.54–496.27) | 465.17 (452.31–528.21) | -3.76% |
| Peak JS heap (MiB) | 158.74 (148.78–175.25) | 167.36 (152.20–184.92) | +5.43% |
| Event-loop p95 (ms) | 4.55 (3.78–9.73) | 4.84 (3.71–6.26) | +6.42% |

The initial series flagged peak RSS (+5.57%); only one of its three pairs exceeded +5%. The second series did not reproduce it (−5.23% at the median). Heap and lag are reported separately; the combined medians do not establish an improvement.

## Default development matrix

15 scenarios per revision, 12 s per case. Cells show main → PR.

| Scenario | Rate (msg/s) | CPU (%) | Median RSS (MiB) | Peak RSS (MiB) | Peak JS heap (MiB) | P95 lag (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| c1-r0-p1 | 0.00 → 0.00 | 1.06 → 0.99 | 246.43 → 246.34 | 247.16 → 247.52 | 57.01 → 56.57 | 0.06 → 0.06 |
| c1-r100-p1 | 99.42 → 99.67 | 29.11 → 27.54 | 349.06 → 347.99 | 378.02 → 381.16 | 97.73 → 92.34 | 2.33 → 1.87 |
| c1-r1000-p1 | 997.24 → 997.59 | 39.37 → 37.17 | 393.96 → 386.07 | 483.20 → 473.34 | 138.02 → 134.78 | 5.33 → 5.36 |
| c1-r5000-p1 | 4981.61 → 4988.20 | 39.78 → 39.15 | 397.61 → 393.99 | 482.86 → 467.85 | 156.07 → 134.67 | 5.99 → 5.31 |
| c10-r0-p1 | 0.00 → 0.00 | 1.09 → 1.07 | 249.72 → 250.51 | 250.49 → 251.12 | 58.46 → 58.63 | 0.06 → 0.06 |
| c10-r100-p1 | 99.75 → 99.75 | 17.14 → 17.68 | 333.91 → 323.43 | 371.22 → 357.19 | 96.24 → 92.20 | 0.55 → 0.76 |
| c10-r1000-p1 | 997.90 → 997.99 | 26.91 → 26.76 | 346.64 → 348.80 | 375.08 → 396.34 | 107.16 → 102.56 | 2.09 → 1.54 |
| c10-r5000-p1 | 4980.28 → 4984.95 | 41.73 → 44.16 | 399.47 → 393.37 | 474.42 → 463.87 | 136.00 → 149.37 | 5.11 → 5.81 |
| c50-r0-p1 | 0.00 → 0.00 | 1.29 → 1.30 | 263.06 → 265.42 | 263.59 → 267.67 | 64.83 → 64.91 | 0.06 → 0.06 |
| c50-r100-p1 | 99.67 → 99.67 | 5.61 → 5.33 | 282.45 → 288.65 | 289.47 → 299.86 | 74.33 → 79.89 | 0.07 → 0.10 |
| c50-r1000-p1 | 997.66 → 997.40 | 25.16 → 27.43 | 362.58 → 374.32 | 416.85 → 433.64 | 115.94 → 120.70 | 1.15 → 1.71 |
| c50-r5000-p1 | 4995.75 → 4971.11 | 28.91 → 32.99 | 372.92 → 388.22 | 416.23 → 427.94 | 130.14 → 135.90 | 1.77 → 2.76 |
| c50-r1000-p4 | 996.49 → 998.91 | 56.69 → 63.99 | 542.18 → 519.96 | 607.68 → 593.79 | 149.56 → 148.86 | 8.12 → 10.94 |
| c50-r5000-p4 | 4988.75 → 4988.40 | 74.37 → 84.21 | 577.54 → 577.52 | 738.18 → 733.18 | 156.95 → 150.06 | 17.02 → 20.10 |
| c100-r5000-p4 | 4989.20 → 4989.23 | 63.51 → 69.04 | 537.74 → 552.64 | 677.88 → 667.13 | 190.27 → 178.54 | 12.35 → 13.25 |

## Follow-up development pairs

Three pairs per case; deltas compare revision medians. The 30 s rows address the four signals left after the first retest. The short-window signals did not persist at 30 s.

| Scenario | Duration | CPU delta | Median RSS delta | Peak RSS delta |
| --- | ---: | ---: | ---: | ---: |
| c10-r1000-p1 | 12 s | +9.79% | -0.13% | -2.31% |
| c10-r5000-p1 | 12 s | -2.39% | -2.69% | -11.35% |
| c50-r1000-p1 | 12 s | -3.53% | -1.37% | -2.92% |
| c50-r5000-p1 | 12 s | +5.06% | -0.29% | +0.95% |
| c50-r1000-p4 | 12 s | -8.15% | -3.28% | -1.49% |
| c50-r5000-p4 | 12 s | +1.62% | +5.77% | +3.41% |
| c100-r5000-p4 | 12 s | +8.10% | +1.21% | +3.17% |
| c10-r1000-p1 | 30 s | -1.40% | +0.77% | +1.39% |
| c50-r5000-p1 | 30 s | -0.96% | -1.44% | -2.36% |
| c50-r5000-p4 | 30 s | +0.13% | +1.63% | +3.70% |
| c100-r5000-p4 | 30 s | -1.01% | +0.16% | -3.27% |

A single pair can differ by more than 5%; this is not a claim of identical performance. The largest median CPU/RSS increase among the four longer development comparisons was +3.70% peak RSS.

## Scope and decision

The in-process generator exercises normalized desktop events through store updates and native rendering, not platform transport, provider enrichment, or SQLite history writes. It does not establish maximum external throughput. [Required CI](https://github.com/Satont/twirchat/actions/runs/46266812042) passed on the measured candidate, including isolated PostgreSQL and desktop builds. No additional refactor is needed for this acceptance; remaining investigations stay in the backlog.
