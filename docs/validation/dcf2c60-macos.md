# Application launcher on macOS

Revision `dcf2c60`, Cargo.lock SHA-256 `fd350d8cc84b105c61ebe762eecfd86aa8d2c89708bf08e82639f088a7f6bb90`. Same [host, toolchain, renderer and test setup](689f265-macos.md). Formatting, 38 macOS and 37 Windows locked workspace tests, and optimized build passed.

Disposable two-window application regained focus after minimization. A second instance launched. Cancellation checks exercised through a deterministic callback. Privileged Accessibility and interactive reveal untested.
