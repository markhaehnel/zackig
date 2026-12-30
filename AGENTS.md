# Repository Guidelines

## Project Structure

Zackig is a Rust 2024 workspace for a macOS and Windows keyboard launcher and calculator. Each crate has its own `src/` directory.

- `crates/zackig/` owns the GPUI Kit interface, resident lifecycle, persistence, and exchange-rate refresh. The bundled default configuration is `assets/config.toml` within this crate.
- `crates/zackig-core/` holds platform-independent session, search, ranking, and configuration logic. `crates/zackig-calc/` handles parsing, evaluation, and result formatting.
- `crates/zackig-platform/` implements native integration in `src/macos/` and `src/windows/`.
- Integration tests live in `crates/zackig/tests/` and `crates/zackig-calc/tests/`. App test fixtures live in `crates/zackig/tests/fixtures/`.

## Build, Test, and Run

Use stable Rust on the target desktop with Xcode on macOS or MSVC and the Windows SDK on Windows. Run these commands from the workspace root.

- `cargo build --workspace --release --locked` builds optimized binaries in `target/release/`.
- `cargo run --release --locked -p zackig` starts the launcher. Exit via **Quit Zackig** in the menu bar or tray.
- `cargo test --workspace --locked` runs the default automated suite.
- `cargo fmt --all -- --check` checks formatting. `cargo clippy --workspace --all-targets --locked` lints the workspace and its test targets.

## Coding Style and Naming

Use rustfmt defaults, including four spaces for indentation. Use `snake_case` for modules, functions, and tests, `UpperCamelCase` for types, and `SCREAMING_SNAKE_CASE` for constants. Keep native API calls in the platform crate and reusable logic in the owning crate.

## Testing Guidelines

Place Rust unit tests in `#[cfg(test)]` modules and integration tests in the owning crate’s `tests/` directory. Name tests for the behavior they check, such as `repeated_thousands_groups`. Cover changed behavior with fixtures or disposable profiles where applicable. For native changes, follow the [desktop acceptance guide](docs/validation/desktop.md) to run opt-in harnesses and manual checks.

## Commits and Pull Requests

Use Conventional Commits with `type(scope): description`. The scope is optional. Write the description in the imperative. Examples include `feat(calc): support localized currency input`, `fix(macos): restore focus after dismissal`, and `docs: add contributor guidelines`.

In pull requests, summarize the behavior change, link related issues when available, and report test results by OS. Attach screenshots for visible changes and identify any desktop checks still pending.
