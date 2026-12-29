# Resident launcher on macOS

Revision `0c418d3`, Cargo.lock SHA-256 `d6b8e3bf1887ba5ef680d04790276c294670fa58474c36e1ac0deef1ea8d2ebf`. Same [host, toolchain, renderer and test setup](689f265-macos.md). Formatting, 22 locked workspace tests, optimized build and release focus suite passed.

Milestone A passed. Atomic replacement, occupied shortcut, live correction, both manual opens, focus, retention and shortcut cleanup passed. The paused rollback test simulated login changes. Shutdown now waits for an outstanding transaction, so slow login operations may delay quit. Single 2× display only. Tray clicks and opening a real editor were not tested.
