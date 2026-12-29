# Resident launcher on Windows

Revision `0c418d3`, Cargo.lock SHA-256 `d6b8e3bf1887ba5ef680d04790276c294670fa58474c36e1ac0deef1ea8d2ebf`. Same [host, toolchain, renderer and test setup](689f265-windows.md). Formatting, 22 locked workspace tests, optimized build and release focus suite passed.

Milestone A passed. The host verified both hashes. Without foreground permission a click recovered the panel. Simulated shutdown during login rollback passed. No persistent setting changed. The optimized executable measured 24.04 MiB. Mixed DPI, manual tray clicks and external editor launch remain untested.
