# Application launcher on macOS

Revision `0bf7dc3`, Cargo.lock SHA-256 `8b1c3928f27521bf36b97fe2d07c132697acb8897c944cd1e737de5f113ab17f`. Same [host, toolchain, renderer and test setup](689f265-macos.md). Formatting, 50 macOS and 49 Windows locked workspace tests, and optimized build passed.

Milestone B passed. Four optimized restart tests, the separate-process cold restart with a real launch receipt, exclusion, cache rebuild, minimized action witness and release focus suite passed. Retraining used simulated receipts. Databases over 128 MiB are preserved with learning disabled. Positive Windows package activation, privileged macOS window control and interactive reveal have not been tested.
