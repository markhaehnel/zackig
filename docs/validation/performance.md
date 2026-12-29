# Release resource probe

Use the [desktop prerequisites](desktop.md) and an unlocked, idle session. Only the J chord is required. Leave the test windows in front. Stop other interactive suites and avoid concurrent builds or indexing. Record the revision, lockfile SHA-256, host and toolchain with each batch.

```sh
cargo test -p zackig --release --test performance measure -- --ignored --test-threads=1
```

Save stdout as JSON lines. Each trial records the probe SHA-256, PID, renderer, native measurements and timings. Accept only a successful exit with three `run` records and one final `report`. Preserve rejected attempts separately, including any `failed_trial` and stderr. Repeat the entire batch after a failure. The harness requires three distinct resident PIDs, a consistent probe binary and backend, valid native counters and all observations. It reports pooled sample counts, median and nearest-rank p95. With three observations p95 is the maximum.

## What is timed

Each disposable profile uses the [desktop harness](desktop.md), a fixture catalog, the real GPUI Kit field, the resident shortcut and an in-process copy destination. No installed-app scan, durable learning, rate request or production clipboard is involved. The SHA identifies the optimized test executable. The regular personal binary has different startup and memory costs.

1. Startup runs from spawning the resident to the ready reply after registration and fixture setup. First edit starts just before sending V to the focused resident and ends at the editor callback reply. The harness verifies the selected application and foreground PID, then erases V and waits for a draw cycle.
2. Type and erase `visual` ten times, targeting one edit every 100 ms. Each callback confirms the expected intermediate editor and session values. Latency includes OS posting, event handling and the reply pipe. A missed deadline fails the trial.
3. Sample visible and hidden idle for five seconds each. CPU is 100 × process user plus kernel time divided by wall time, on a one-logical-core scale. The witness and driver are separate. Short idle samples are sensitive to scheduler resolution. macOS records physical footprint. Windows records committed private bytes and working set, including shared resident pages. Keep these measures separate.
4. Discard three warmups and time 15 more shows. `shows_ms` runs from the witness command to observed visibility, foreground PID and native key status, including polling at roughly 1 ms and Windows modifier release. Windows grants foreground rights to the disposable PID before each show. Escape must restore the witness after each activation. Including the initial open there are 38 focus checks per process. Neither callback nor focus timings measure frame presentation, physical input or energy.

## Comparison

The local [Mac parity spike](../../spike/parity/README.md) and [Windows spike](../../spike/windows/README.md) are disposable references outside Git. Their GPUI Kit show timers measured narrower activation paths. The Mac resource mode skipped shortcut registration. The Windows spike used a foreground witness and different key delivery. Avoid interpreting the difference in show or input timing as a renderer regression. Neither spike establishes a startup baseline. The new workload omits the separate synthetic tree benchmark. Compare CPU and native memory on the same host, allowing for the resident shell and instrumentation.

## Mac investigation

The sandboxed preflight could not post events. With existing permission, two early probes failed because the initial edit took 151 and 170 ms. Separating first input from steady typing keeps both observations and the entire 120-edit workload. No failed sample contributes to the final batch.

An exploratory three-process batch (probe SHA-256 `fb4c4fee832f24c2dcafb4464018f13ac59750a4baa821fe64370070273c8795`) saw 3 of 45 shortcut-to-focus samples above 500 ms, one in the first process and two in the third. The other 42 were below 63 ms. The macOS show path calls activation and key ordering directly. The 300 ms recovery timer only runs when registration fails, which the probe rejects. The witness holds the shortcut down for 20 ms, and the timer includes event delivery, foreground handoff and status polling. The probe cannot attribute these outliers to a single stage. Keep them visible and repeat the complete batch when investigating responsiveness.

One later attempt on the rebuilt probe timed out waiting for focus during warmup after all 120 edits in process one. It failed before measured shows began. A complete repeat follows separately.

## macOS release batch

Revision `d0caeb1`. Apple M1 Pro, macOS 27.3.1 (26C91), Rust 1.101.0, GPUI Metal. Cargo.lock SHA-256 `2101c8844da91892a0c99518f667ec54ae04ab55df6e83f49f9fde715fc05fe1`. Probe SHA-256 `9abae02c367406c3f926f2f8a83998022626ff879f6e976e5afe1c12341c509b`. All 114 focus checks passed across three fresh processes.

| Observation | Samples | Median | p95 |
| --- | ---: | ---: | ---: |
| Startup, ms | 3 | 302.168 | 326.818 |
| First edit, ms | 3 | 70.465 | 137.696 |
| Paced callback, ms | 360 | 3.173 | 8.596 |
| Warm shortcut to focus, ms | 45 | 25.056 | 520.140 |
| Typing CPU, % | 3 | 5.033 | 5.113 |
| Visible idle CPU, % | 3 | 0.513 | 0.534 |
| Hidden idle CPU, % | 3 | 0.154 | 0.171 |
| Visible footprint, MiB | 3 | 30.376 | 30.642 |
| Hidden footprint, MiB | 3 | 26.876 | 27.345 |

For comparison with the GPUI Kit spike's arithmetic means, typing CPU averaged 5.00% (spike 3.98%), visible idle 0.510% (0.613%), hidden idle 0.157% (0.103%) and hidden footprint 26.96 MiB (30.45 MiB). Each edit now passes through the session, query routing and a validation callback with IPC. These add work to the widget benchmark. The short samples cannot isolate the cost of each component.

## Windows rapid reopening investigation

Three unmodified attempts on `d0caeb1` exited 101 with a focus timeout. Each failed process had completed 120 paced edits. The failures were in trial 1 after 14 measured shows, trial 2 after one show and trial 1 after six shows. A separate diagnostic with a 50 ms pause passed and is excluded.

A Windows event trace showed a new shortcut press suppressed by the session's repeat guard. The previous release arrived 1.48 ms later. The pinned global-hotkey 0.11.0 registers with MOD_NOREPEAT and polls for key release every 10 ms. Two distinct Windows presses can therefore arrive before the first release notification. The Windows integration now clears the session latch on each OS-filtered press. The macOS path retains release-based suppression. The probe cadence and focus checks are unchanged.

## Windows release batch

Revision `66982fb`. Windows 11 Pro build 26300, Ryzen 7 9800X3D, RTX 5080, hardware D3D11, Rust 1.100.1 MSVC. Cargo.lock SHA-256 `2101c8844da91892a0c99518f667ec54ae04ab55df6e83f49f9fde715fc05fe1`. Probe SHA-256 `e46806baa26fda1db1780eae36a155a976e1eefbb39250a2ee4f659d1fee6f3b`. Native workspace tests passed with 98 successes and four ignored. The unchanged probe passed all 114 focus checks on the first attempt after the fix, across three fresh processes.

| Observation | Samples | Median | p95 |
| --- | ---: | ---: | ---: |
| Startup, ms | 3 | 233.977 | 243.799 |
| First edit, ms | 3 | 3.661 | 3.803 |
| Paced callback, ms | 360 | 1.155 | 2.007 |
| Warm shortcut to focus, ms | 45 | 9.439 | 11.069 |
| Typing CPU, % | 3 | 2.734 | 3.906 |
| Visible idle CPU, % | 3 | 0.312 | 1.562 |
| Hidden idle CPU, % | 3 | 0.000 | 0.312 |
| Visible private bytes, MiB | 3 | 70.973 | 71.188 |
| Visible working set, MiB | 3 | 68.520 | 68.656 |
| Hidden private bytes, MiB | 3 | 70.562 | 70.777 |
| Hidden working set, MiB | 3 | 68.539 | 68.676 |

On the same Windows host, median private memory rose by about 4.7 MiB visible and 4.4 MiB hidden from the GPUI Kit spike's 66.3 and 66.2 MiB. Median working sets remained within 0.2 MiB of the spike's 68.7 and 68.5 MiB. The extra private allocation in the resident harness did not produce a similar increase in resident pages. The counters alone cannot identify its owner.

Median typing CPU was 2.734% against 9.607% in the spike's continuous typing trials. The pacing matched, but event delivery and instrumentation differed. Visible and hidden idle medians were close to the spike's 0.313% and 0%. Five-second samples have coarse resolution. Both Windows probes used a foreground grant, so these runs leave unassisted activation to the desktop checks.
