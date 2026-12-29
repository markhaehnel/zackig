# Application launcher on macOS

Revision `90a19a0`, Cargo.lock SHA-256 `bed6f4c387afab4d9180aed3b62a1d5c1cb3130f329c49e973fc363d0cafeb17`. Same [host, toolchain, renderer and test setup](689f265-macos.md). Formatting, 80 macOS and 79 Windows locked workspace tests, and optimized build passed.

All four release copy mode tests and the private Mac pasteboard test passed. The adapter was verified separately from dismissal. The stripped binary grew by 53,616 bytes including locale support.
