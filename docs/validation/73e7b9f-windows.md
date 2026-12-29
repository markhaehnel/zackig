# Application launcher on Windows

Revision `73e7b9f`, Cargo.lock SHA-256 `75eff9e3b0a062c836d89926caeb56c5d57ba3fc380deb4d284238ad03879f4f`. Same [host, toolchain, renderer and test setup](689f265-windows.md). Formatting, 93 macOS and 92 Windows locked workspace tests, and optimized build passed.

Both hashes verified. Offline tests passed. One live request returned HTTP 200 but the payload was rejected. Further investigation identified a EUR identity quote not covered by the synthetic fixture.
