# Resident launcher on Windows

Revision `e27b1d7`, Cargo.lock SHA-256 `2101c8844da91892a0c99518f667ec54ae04ab55df6e83f49f9fde715fc05fe1`. Same [host, toolchain, renderer and test setup](689f265-windows.md). Formatting, 105 macOS and 104 Windows locked workspace tests, optimized build and release focus suite passed.

Four opt-in tests were skipped in the normal suite. Both hashes verified. Release native discovery, rejection of a missing package, desktop round trip, action witness and four restart tests passed. Live rates passed on ca0a90d. Private clipboard station access was denied during T15, so copy testing used isolated adapters. The preserved executable matches the release output after testing. Size 30,391,296 bytes, SHA-256 4e1c5c11ba49197573535ff8e52ded32e08549de901d19f9375c4311fac9b4c3. See [manual checks](desktop.md) and [implementation notes](implementation-notes.md).
