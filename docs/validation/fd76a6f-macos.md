# Application launcher on macOS

Revision `fd76a6f`, Cargo.lock SHA-256 `955529262d73d35384af8b7fd4d13a0a30f6cbd419e6acd91a9d2a27edca7100`. Same [host, toolchain, renderer and test setup](689f265-macos.md). Formatting, 32 macOS and 31 Windows locked workspace tests, and optimized build passed.

Native discovery passed along with case variant normalization and preservation of the prior catalog on root errors. Public handler enumeration is limited to selected types outside scanned directories.
