# Zackig

A private keyboard launcher and calculator for macOS and Windows. Build on the desktop you want to use, with stable Rust (edition 2024) and the native development tools. The tested setups use Xcode on macOS and MSVC with the Windows SDK on Windows.

```sh
cargo test --workspace --locked
cargo build --workspace --release --locked
cargo run --release --locked -p zackig
```

You can also run `target/release/zackig` or `target\release\zackig.exe` directly. Keep the executable in a stable location if enabling launch at login. Start one instance per session. Choose **Quit Zackig** from the menu bar or tray to exit. Escape only dismisses the window.

## Releases

Push a `v`-prefixed semantic version tag to build and publish a GitHub Release. For example, tag the release commit with `git tag -a v1.2.3 -m "Zackig v1.2.3"` and push it with `git push origin v1.2.3`. A tag such as `v1.2.3-rc.1` publishes a prerelease.

Each release includes a standalone macOS executable for Apple Silicon in a `.tar.gz` archive and a Windows x64 executable in a `.zip` archive. The workflow ships these builds without distribution signing or notarization.

## Daily use

Press Option + Space or Alt + Space. Type an app name, use the arrows to select and press Enter to launch or focus. Shift + Enter requests another instance when supported. Command/Control + Enter reveals an available target. Up in an empty field recalls completed queries. Escape keeps the draft selected on reopening for 30 seconds by default.

Try `1 / 3`, press Tab and append ` * 3` to continue with full precision. Enter copies the plain value and Shift + Enter copies the formatted result. Copy and Tab update `ans`. Calculation history and drafts stay in memory until quit.

Currency inputs can mix ISO codes, symbols and common English or German names. Try `5€ in $`, `€5 to USD`, `5 Euro in Dollar`, `5 Schweizer Franken in Euro` or `5 Canadian dollars to yen`. Symbols work on either side of the amount. Names are case-insensitive.

Dollar ($) means USD, pound or Pfund (£) means GBP, and yen (¥) means JPY. Use explicit codes for other currencies. In weight conversions like `5 pounds in kg`, pounds still means lb.

## Settings and recovery

Open [config.toml](crates/zackig/assets/config.toml) via the menu or Command/Control + comma. The first run creates a personal copy. Edit the existing tables and save. Platform tables override matching shared keys. If the shortcut is taken, choose a free chord such as `hotkey = "Ctrl+Alt+Shift+J"` in `[general]`. Invalid reloads retain the last working settings. Correct the indicated line and save again. To recover defaults, quit, rename the config as a backup and restart.

| Data | macOS | Windows |
| --- | --- | --- |
| Settings | `~/Library/Application Support/Zackig/config.toml` | `%APPDATA%\Zackig\config.toml` |
| Learned app associations and usage | `~/Library/Application Support/Zackig/learning.redb` | `%LOCALAPPDATA%\Zackig\learning.redb` |
| Rebuildable app metadata, icons and rates | `~/Library/Caches/Zackig/Cache/` | `%LOCALAPPDATA%\Zackig\Cache\` |

Quit before moving data. Preserve damaged learning data for recovery. A fresh database starts with no learned rankings. Removing `rates.redb` loses offline conversion until the next successful refresh.

## Opt-ins and limits

Launch at login and precise macOS window control default to off. Ordinary macOS activation targets the application. Precise control needs Accessibility access. Minimized windows, additional instances, reveal actions and foreground activation depend on the target and OS. On Windows, click the panel if the OS denies foreground activation.

Currency conversion is on by default. Try `100 USD in EUR`. To opt out, set `enabled = false` under `[currency]`. The only rate request is a background fetch of the [Frankfurter EUR table](https://api.frankfurter.dev/v2/rates?base=EUR). Conversion runs locally. No amounts or searches are sent. Expect daily refreshes, dated results and a stale warning after 72 hours. The last valid table works offline. Without a table, rates are unavailable. Disabling currency stops refresh and conversion. See [Frankfurter](https://frankfurter.dev/) for source details and terms.

See [desktop acceptance](docs/validation/desktop.md) for manual checks and [performance](docs/validation/performance.md) for repeatable release probes. Automated checks leave physical input, native IME and mixed-display behavior to attended verification.
