# Resident launcher on Windows

Revision `093060b`, Cargo.lock SHA-256 `d6b8e3bf1887ba5ef680d04790276c294670fa58474c36e1ac0deef1ea8d2ebf`. Same [host, toolchain, renderer and test setup](689f265-windows.md). Formatting, 21 locked workspace tests, optimized build and release focus suite passed.

Patch and lock hashes verified. Both rollback regressions, live reload, shortcut conflict recovery and click recovery without a foreground grant passed. Login changes were simulated. The optimized executable measured 24.03 MiB.
