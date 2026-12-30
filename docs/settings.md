# Settings and local data

Choose **Open Config** in the menu bar or tray, or press <kbd>Command</kbd> + <kbd>,</kbd> on macOS or <kbd>Ctrl</kbd> + <kbd>,</kbd> on Windows while Zackig is open. The first run creates a personal copy of the [default config](../crates/zackig/assets/config.toml).

Edit `config.toml` and save to apply changes. Platform tables such as `[windows.general]` override shared settings. If a shortcut is taken, try `hotkey = "Ctrl+Alt+Shift+J"` under `[general]`. An invalid edit keeps the last working settings. To restore defaults, quit Zackig, rename `config.toml` as a backup, and restart.

## Defaults

- Zackig follows the system theme and opens on the primary display.
- Press <kbd>Up</kbd> in the empty launcher to recall a completed query. Zackig remembers up to 50 queries while it runs and restores a dismissed draft for up to 30 seconds.
- Calculator output and clipboard formatting follow the system locale. Approximate results are displayed with up to 10 significant digits.
- [Currency conversion](currency.md) is enabled. Launch at login and precise macOS window control are off. Precise window control requires Accessibility access. If you enable launch at login, keep the executable in a stable location.

## Files

| Data | macOS | Windows |
| --- | --- | --- |
| Settings | `~/Library/Application Support/Zackig/config.toml` | `%APPDATA%\Zackig\config.toml` |
| Learned app rankings | `~/Library/Application Support/Zackig/learning.redb` | `%LOCALAPPDATA%\Zackig\learning.redb` |
| App metadata, icons, and exchange rates | `~/Library/Caches/Zackig/Cache/` | `%LOCALAPPDATA%\Zackig\Cache\` |

Quit Zackig before moving these files. Back up `learning.redb` to preserve learned rankings. Removing `rates.redb` clears offline currency rates until the next successful refresh.
