# Resident launcher on macOS

Revision `66982fb`, Cargo.lock SHA-256 `2101c8844da91892a0c99518f667ec54ae04ab55df6e83f49f9fde715fc05fe1`. Same [host, toolchain, renderer and test setup](689f265-macos.md). Formatting, 99 macOS and 98 Windows locked workspace tests, optimized build and release focus suite passed.

Milestone E. macOS workspace had three opt-in tests ignored. Native discovery, private clipboard, desktop round trip, launch and four restart cases passed separately. The live test already passed on ca0a90d and was intentionally excluded. Production SHA-256 df2f752e73c492fa8ff22a561429930d3e041bfeb2c01e73af9624fc53b45508. See [measurements](performance.md) and [manual gaps](desktop.md).
