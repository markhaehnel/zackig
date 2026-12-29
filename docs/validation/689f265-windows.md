# Resident settings on Windows

Revision `689f265`, Cargo.lock SHA-256 `25f9667a4dbc6f14d1d634ca2ebad43684fb21518e23a7afe8df9a6f3f398956`. Same [host, toolchain and renderer](7a0446d-windows.md). Patch and lock checksums, formatting, 19 locked tests, optimized build and release focus suite passed. The release executable measured 23.99 MiB.

Waiting for child readiness resolved the foreground grant race. Without a grant the panel remained available and a click recovered focus. An occupied shortcut preserved the old configuration. Live correction, shortcut replacement and release passed. The disposable test did not change login or persistent shortcut settings. Manual tray interaction, external editor and mixed DPI were not verified.
