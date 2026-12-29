# Resident launcher on Windows

Revision `66982fb`, Cargo.lock SHA-256 `2101c8844da91892a0c99518f667ec54ae04ab55df6e83f49f9fde715fc05fe1`. Same [host, toolchain, renderer and test setup](689f265-windows.md). Formatting, 99 macOS and 98 Windows locked workspace tests, optimized build and release focus suite passed.

Milestone E. Windows workspace had four opt-in tests ignored. Native discovery, missing package rejection, desktop round trip, action witness and four restart cases passed separately. The live test passed on ca0a90d. Private clipboard access was unavailable. Production executable 30,362,112 bytes, SHA-256 e20d41aa46368e781ec072f4917a76c30e8ec04a0f8220402abdfcb325c545ac. See [measurements](performance.md) and [manual gaps](desktop.md).
