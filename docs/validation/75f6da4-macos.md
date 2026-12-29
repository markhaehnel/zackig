# Resident failure recovery on macOS

Revision `75f6da4` used the [same machine, renderer, toolchain, lockfile and focus procedure](3223468-macos.md). Formatting, eight locked workspace tests, the optimized build and the complete release focus test passed. The new tests cover retry after a failed hide, preserving the blur observer, and lock reacquisition after a manual launch monitor error. The MSVC cross-check passed. Windows desktop validation remains pending.
