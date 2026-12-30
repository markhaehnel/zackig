# Zackig

Zackig is a keyboard launcher and calculator for macOS and Windows. Open apps, do quick math, and convert units, currencies, and time zones from the same search box.

## Get Zackig

Download the archive for your platform from [GitHub Releases](https://github.com/markhaehnel/zackig/releases).

- **macOS (Apple Silicon)** — Extract the `.tar.gz` and run `./zackig` from the extracted folder in Terminal.
- **Windows (x64)** — Extract the `.zip` and run `zackig.exe`.

Zackig stays in the menu bar or system tray. Choose **Quit Zackig** there to stop it. Release builds ship without distribution signing or notarization.

## Use Zackig

Press <kbd>Option</kbd> + <kbd>Space</kbd> on macOS or <kbd>Alt</kbd> + <kbd>Space</kbd> on Windows. Type an app name, use the arrow keys to select it, and press <kbd>Enter</kbd> to open or focus it. Zackig learns which apps you pick for each search.

Try `1 / 3`, `5 pounds in kg`, or `100 USD in EUR`. With a calculation selected, press <kbd>Enter</kbd> to copy the value, <kbd>Shift</kbd> + <kbd>Enter</kbd> to copy the formatted result, or <kbd>Tab</kbd> to keep calculating at full precision. Press <kbd>Esc</kbd> to dismiss the launcher.

## Settings and privacy

Choose **Open Config** in the menu bar or tray, or press <kbd>Command</kbd> + <kbd>,</kbd> on macOS or <kbd>Ctrl</kbd> + <kbd>,</kbd> on Windows while Zackig is open. The config lets you change the shortcut, add aliases, or enable launch at login. See [settings and local data](docs/settings.md) for defaults and config locations.

Searches, calculations, and learned rankings stay on your device. Currency conversion is on by default and uses a rate table downloaded from Frankfurter. See the [currency guide](docs/currency.md) for examples and how to turn it off.

## Build from source

Use stable Rust. On macOS, install Xcode with the Metal toolchain. On Windows, install MSVC and the Windows SDK.

```sh
cargo run --release --locked -p zackig
cargo test --workspace --locked
```

The [release workflow](.github/workflows/release.yml) builds both platforms when a `v`-prefixed version tag is pushed. For desktop testing, see the [validation guide](docs/validation/desktop.md).

## License

Copyright © 2026 Mark Hähnel. Zackig is licensed under the [GNU General Public License, version 3 only](LICENSE) (`GPL-3.0-only`).

Choose **Licenses** in the launcher, menu bar, or tray to read the license and third-party notices offline.
