# Resident launcher on macOS

Revision `e27b1d7`, Cargo.lock SHA-256 `2101c8844da91892a0c99518f667ec54ae04ab55df6e83f49f9fde715fc05fe1`. Same [host, toolchain, renderer and test setup](689f265-macos.md). Formatting, 105 macOS and 104 Windows locked workspace tests, optimized build and release focus suite passed.

Three opt-in cases were skipped in the normal test suite. Native discovery and private clipboard passed separately in release mode. The full desktop round trip, two-window launch and four restart cases passed. Live rates passed on ca0a90d and were not requested again. Production binary 24,476,320 bytes, SHA-256 b6aa79067d50f4b5950ba2e83192e2181980fd7fccb12e0789e4ed74a1426b4b. See [manual checks](desktop.md) and [implementation notes](implementation-notes.md).
