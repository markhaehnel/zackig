# Zackig input check on macOS

- Revision `7a0446d`, tree `99f2e17ad76d27287766326d744452f5d15a4a7f`
- Cargo.lock SHA-256 `1fe678a1361ce66830979f5c5fdf6061733905633f1ef899cb55e1fca891daf2`
- macOS 27.3.1 (26C91), Apple M1 Pro, Rust and Cargo 1.101.0, GPUI 0.3.0 with the default macOS Metal backend
- Formatting, locked workspace tests (one integration test) and locked workspace release build passed.

The GPUI test covered middle deletion, insertion and select-all replacement. A disposable local app bundle containing the release executable accepted the first character without a click. The accessibility value updated with each edit. Double-click selection was visible and typing replaced the entire word. The test process was stopped afterward. This version has no profile storage.

## Windows status

The matching Windows host was offline. The macOS host successfully ran `cargo check --locked --workspace --tests --target x86_64-pc-windows-msvc` with Homebrew LLVM on PATH after the initial attempt lacked llvm-rc. Native build, execution and desktop checks remain pending.
