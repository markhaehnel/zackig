# Application launcher on Windows

Revision `90a19a0`, Cargo.lock SHA-256 `bed6f4c387afab4d9180aed3b62a1d5c1cb3130f329c49e973fc363d0cafeb17`. Same [host, toolchain, renderer and test setup](689f265-windows.md). Formatting, 80 macOS and 79 Windows locked workspace tests, and optimized build passed.

Patch and lock hashes verified. Four optimized copy tests passed. Native clipboard verification was blocked twice by ERROR_ACCESS_DENIED when creating the private station. The general clipboard remained untouched. Native readback remains unverified.
