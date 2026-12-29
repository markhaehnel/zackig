# Application launcher on Windows

Revision `c6f185f`, Cargo.lock SHA-256 `955529262d73d35384af8b7fd4d13a0a30f6cbd419e6acd91a9d2a27edca7100`. Same [host, toolchain, renderer and test setup](689f265-windows.md). Formatting, 30 macOS and 31 Windows locked workspace tests, and optimized build passed.

Patch and lock hashes verified. Native discovery including shortcut filtering, deduplication, icon extraction, last good mapping and removal passed. Symlink creation denied (1314), UNC rejection fallback tested.
