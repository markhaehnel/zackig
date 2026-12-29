# Zackig implementation notes

## Rulings I made

| Step | Choice and trade-off |
| --- | --- |
| Setup | The empty repository uses a dedicated branch in the original working directory. Branches share local ignored files. |
| Input | Started with the real GPUI Kit field before attaching providers. Dependency warnings are tracked separately because compiler upgrades can affect them. |
| Sequencing | Connected settings, ranking, typed rows and confirmed actions when each consumer existed. Earlier evidence only covers features available at that revision. |
| Desktop gates | Sent only production source, tests, Cargo manifests and lockfile updates to the authorized Windows chat. Manually matched snapshots avoid publishing the project but require hash checks. |
| Currency candidates | Evaluated the ECB and Frankfurter. Coverage and reuse terms matter for a reusable offline cache. |
| Currency source | Used Frankfurter’s default blend and a 72-hour warning, with actual observation dates. This introduces a single provider dependency without guaranteed availability. See [source selection](../currency.md). |
| Ignore rules | Kept the baseline ignore file because it already excluded local experiments and captures. Additional local state needs matching exclusions. |
| Windows placement | Coupled deferred placement and foreground recovery to the layout change. Earlier hidden-window checks failed until the corrected layout was tested. |
| Windows test startup | Added an explicit readiness handshake before the foreground grant. A grant is a controlled test condition. Separate ungranted runs required click recovery. |
| App fixtures | Injected sample catalogs only into test profiles. The intermediate search build had no production results until native discovery landed. |
| macOS catalog | Used standard folders, selected public Launch Services handler lookups and configured folders. Uncommon handlers outside these roots can be missed. |

## Deferred minors and follow-up checks

- **Focus and editing.** macOS activation reports visibility before AppKit confirms key status. Test OS-denied focus and exact restoration with multiple windows. The native harness now reads the hidden editor and waits for selection. Verify viewport scrolling and panel origin on more display arrangements. Some IMEs report whole-field replacements, which discard a protected operand.
- **Configuration and search.** The 4,096-byte search cap can exclude an exceptionally long configured alias. Expected shortcut conflict diagnostics remain visible in test output. Native Windows symlink creation was denied, so UNC rejection was tested instead. A transient registry enumeration error could omit optional sources. A non-decodable mounted volume name could prevent indexing. Learning storage failures can become visible only on the next action.
- **Calculator.** The output digit limit is enforced, including tiny fractions. Some very large fractional unit exponents may report a limit before an invalid-domain error. For reciprocal measures that are ambiguous until later terms, spell out metres or minutes. Use a space between an IANA zone and an attached offset. Panel-level clipboard failure handling has a regression test. The private Windows station was denied, leaving native clipboard readback unverified.
- **Automation.** The desktop suite now checks the hidden field and preview state. A few tests still use fixed timing. The 29-second retention sample can fail on an unusually late wake. Several failures report a panic instead of identifying the high-level probe step. Cache loading after disable and future observation dates are tested. A full scheduler test with a request counter would strengthen opt-in coverage. Failed performance trials retain partial edit and show data but can omit other completed counters.
- **Manual checks.** See [desktop acceptance](desktop.md) for positive packaged app launch, Reveal, precise macOS Accessibility behavior, fullscreen, physical keyboard and native IME testing. No user login configuration was changed.

## Whole-branch review

The final source revision [passed on macOS](e27b1d7-macos.md) and [Windows](e27b1d7-windows.md). Missing optional folders now leave healthy registrations usable. Session history keeps the typed Tab operand, and dismissing an empty field resets its undo state. Watcher errors request a rescan and show a warning. Repeated thousands separators are accepted after validation. Windows seeds foreground tracking only when hook registration succeeds.

Two edge cases remain. A manually altered rate string with multiple decimal points could be interpreted as a grouped integer. The HTTP transport accepts JSON numbers, which cannot contain this syntax. Also, a retained entry from an offline portable root can take precedence over a fresh duplicate with the same bundle ID. Dispatch still checks the target before launching.

[Performance measurements](performance.md) refer to the instrumented builds listed there, before the final fixes. The Mac warm-focus tail and one failed warmup remain unexplained. Three runs do not establish device-independent latency or energy use.
