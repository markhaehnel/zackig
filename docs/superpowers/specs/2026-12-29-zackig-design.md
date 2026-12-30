# Zackig v1 design

29 December 2026 · Approved by Mark

> This is the original v1 design. The project now publishes [release builds](../../../README.md#get-zackig) and enables [currency conversion](../../currency.md) by default.

Zackig is a keyboard launcher and calculator for macOS and Windows. Mark wants the shortcuts and habits he uses in Alfred to work on his Windows machine too. The everyday test is whether he can open a familiar app or work out an expression without breaking concentration.

Zackig replaces the working title Dash. The existing folder and throwaway benchmarks keep their historical names. Start with personal builds, keep the work private, and preserve the option to open-source it later. Write repository material in English. No public release, license selection, store distribution or signing infrastructure is part of v1.

## Scope and priorities

- Support installed and portable applications, fast keyboard search, aliases, exclusions and learned ranking.
- Evaluate arithmetic, percentages, time, dates, units and optional currency conversions in the same field. Preserve precision while continuing a calculation.
- Give both platforms the same interaction model, with platform conventions for modifier keys. Use Rust for all application code, including OS integration.
- Keep the launcher useful offline. No account, telemetry, synchronization service or network requests for search. Exchange rates are the only proposed runtime network feature.
- Exclude file and folder search, arbitrary commands, scripts, custom launch URLs, clipboard management, workflows, external plugins, window management and AI. No settings UI, theme editor, custom themes or plugin API. Plotting, QR codes and color tools are future examples only.

A lost first keystroke, an incorrect calculation presented confidently, focus stolen after an outside click, or a changing favorite caused by one accidental selection would each undermine the product.

**Decision status.** The selected product behavior and stack are described below. Defaults labeled proposed, the internal module boundaries, tuning values and test gates are design recommendations for review. The examples specify behavior without freezing the entire English grammar.

## Interaction

Use the Classic layout. A single field sits above a compact result list. App rows have icons. Calculations use the same highlighted row style. The selected row shows the action that pressing Enter would take. Modifier changes update the hint immediately, including when a modifier is released. No persistent footer.

```text
  vi│
  ◆  Visual Studio Code                           Open ↵
     Vivaldi
     Vim

  8:00 + 4 hours - 30 m + 40min│
  =  12:10                                        Copy ↵
```

Use one fixed design with light, dark and automatic system appearance. Primary display by default, with focused-window and pointer display options. Resolve the display before taking focus and fall back to primary if unavailable. Proposed geometry is a centered, borderless window near the upper third of the usable display. Keep the input stationary as results grow downward, up to eight visible rows. Constrain to usable bounds at the current display scale. Show only the field for an empty query. Avoid opening animations and permanent Dock or taskbar entries.

| Input | Application | Calculation |
| --- | --- | --- |
| Enter | Launch or focus | Copy plain value |
| Shift + Enter | Request a new window or instance | Copy formatted value with units |
| Command + Enter on Mac, Control + Enter on Windows | Reveal location | No special action |
| Tab | No special action | Continue with the result in the field |
| Up / Down | Move selection | Move selection if there are multiple results |
| Escape or global shortcut while open | Dismiss | Dismiss |

For running apps, focus the most recently active suitable window, restoring it if minimized. Request reopening if no window is available. A new instance is best effort. Hide unavailable actions, such as revealing a packaged app without a shell location. Never terminate an app to create an instance.

**Proposed macOS permission policy.** Start with ordinary application activation and reopening, without a permission prompt. If precise window control requires Accessibility access, offer that enhancement only on explicit opt-in. If unavailable or declined, keep application-level activation and focus restoration working. Test both paths and document limits for minimized and multi-window apps. No permission is needed by design for search or calculation.

### Session and focus

Run a single resident process per user session. On explicit activation, remember the foreground application and window, select the target display, show the launcher and focus the field. The global shortcut should work even when no Zackig window is visible. Suppress key repeat for the toggle. Escape and toggle dismiss and return to the prior valid target. If the user clicks elsewhere or changes apps, dismiss without reclaiming focus. On launch or reveal, let the destination take focus. After successful copying, return to the previous app. Ignore late blur events from an earlier activation.

- Retain an unfinished query for **30 seconds** from dismissal. Reopen with all text selected. Typing replaces the selection and Right continues at the end. Clear on expiry or successful launch or copy. Failed actions should preserve input and show a useful recovery message.
- Up in an empty field enters in-memory history. Proposed capacity is 50 completed queries, newest first, deduplicated. Down past the newest returns to the empty field. Keep history separate from ranking. Zero disables each respective retention setting. Clear session data on quit.
- Proposed shortcut defaults are Option + Space and Alt + Space, subject to registration testing. Both may conflict with the OS or another launcher. Keep the existing binding if a reload fails. On first-run failure, show an actionable error with a way to open the TOML file. Never change OS bindings. Control + Option/Alt + Shift + J was only a test binding.
- Proposed conveniences are Command/Control + comma to open the config, Command/Control + 1–9 for direct selection of visible rows, and a minimal menu bar or tray menu for opening the config and quitting. Start manually for development. Login launch is optional and off by default.

## Query handling and app search

Route everyday expressions and app names automatically. Reserve explicit keyword plus space for future specialized tools. No special keyword is necessary for v1. Explicit app aliases win on an exact match. Otherwise, a complete valid expression gets the primary calculation row. Retain ordinary app matches for ambiguous text. Avoid surfacing parse noise on partial input. For clearly mathematical invalid expressions, show a non-actionable error for invalid dimensions, division by zero or limits. Never copy a stale answer.

Discover applications through standard application locations and OS registration on macOS, and Start Menu application shortcuts, registered applications and packaged apps on Windows. Include configurable additional directories for portable applications. Filter shortcuts to application targets. No whole-disk scans. Resolve duplicate identities using native IDs and canonical locations as appropriate. Changes should refresh the in-memory snapshot asynchronously. Revalidate missing or moved targets before use.

Rank eligible apps in this order.

1. Apply exclusions before ranking. Explicit aliases are deterministic. Reject conflicting aliases when loading configuration.
2. Prefer the association learned for the exact normalized query. Case-insensitive associations for v, vs and vsc remain independent.
3. Score the rest by exact name, prefix, word starts, initials and ordered fuzzy matching, combined with frequency and recency. Break ties deterministically by name and identity.
4. Only try typo correction when normal matching has no good candidate. Start with at least four characters and one insertion, deletion, substitution or adjacent transposition. Tune the threshold with real app lists.

Boost the first successful selection immediately. Strengthen repeat choices. An established preference survives one alternative selection and yields after repeated alternatives. Only confirmed launches and focus actions count. Do not persist arbitrary typed expressions, unsuccessful searches or cancellation. Persist only the normalized app-query key and launch statistics needed for learning. Test accidental selections, intentional retraining, recency decay and alias precedence. Exact scoring weights, matching library and decay are left to implementation.

## Calculator

Use a deterministic English grammar and a typed evaluator. Read both comma and dot as decimal separators when a single separator occurs. A single 1,234 means 1.234. Accept unambiguous grouped input such as 1,234.56 and 1.234,56 after validating grouping. Do not silently drop malformed punctuation. Input language is independent of output locale. Preserve meaningful unit case such as MB and Mb. Infer m as minutes in clock arithmetic and meters in length contexts. Reject unresolved ambiguity.

| Input | Expected value or meaning |
| --- | --- |
| 0.1 + 0.2 | Exactly 0.3 |
| 1 / 3 * 3 | Exactly 1 |
| 2^64 + 1 - 2^64 | Exactly 1 |
| 15% of 240 | 36 |
| 149.99 + 19% | 178.4881 before display rounding |
| 15% off 200 | 170 |
| sqrt(144), sqrt(2), sin(1) | Exact 12, approximate root, sine in radians |
| 8:00 + 4 hours - 30 m + 40min | 12:10 |
| 23:30 + 2h | 01:30 with a next-day indication |
| 06:00 - 22:00 | Signed difference of −16 h |
| 22:00 to 06:00 | Forward range of 8 h |
| 08:00 to 17:00 - 30min | 8 h 30 min |
| today + 14 days | Calendar addition from the local reference date |
| 14:00 Berlin in New York | 09:00 on 15 March 2026 |
| 1/8 inch in mm | 3.175 mm |
| 1kg + 250g | 1.25 kg |
| 2.5m * 3m in cm² | 75,000 cm² in an English display locale |
| 200°C in F | 392°F |
| 1.5 GiB in MB | 1610.612736 MB |
| 1 kg + 1 m | Reject incompatible dimensions |

Use Dashu rational numbers for finite decimal input, exact arithmetic, scale factors and relative percentages. Preserve exact roots where possible. Promote to controlled-precision Dashu floating point for irrational and transcendental results. Keep guard digits and mark approximations appropriately. Bound parsing depth, exponents, expanded output and computation. Test precedence, unary signs, powers, nested parentheses, percentages, roots, logarithms and trigonometry. No named variables.

Start a curated catalog with length, area, volume, mass, speed, temperature, time and digital storage. Track dimensions through multiplication and division. Handle absolute temperatures separately from linear scales. Support common abbreviations, plural names, optional whitespace and conversion via in or to. Handle mixed measures such as 5ft 11in. Use Jiff for calendar and zone calculations. Separate wall-clock arithmetic from elapsed zoned time. Proposed policy for equal endpoints is zero duration. Use a local reference clock, known city mappings and IANA identifiers. Surface ambiguous or nonexistent local times without guessing.

### Output and continuation

- Format for the system locale by default, with a configurable override. Proposed display precision is ten significant digits for approximations. Show exact integers in full within size limits.
- Enter copies a plain numerical value with no grouping or units. Shift + Enter copies the localized formatted result. Proposed plain duration output is decimal hours unless the user requested a specific unit. Preserve clock and date notation. Allow an independent clipboard locale.
- Keep ans as the last confirmed typed result, including units. Proposed confirmation points are successful copy and Tab. Live results never replace ans. Tab continues from a typed value even if its display was rounded. Preserve that value while appending operations, and invalidate it when the displayed operand itself is edited. Test a third followed by multiplication by three. Clear ans on quit.
- The original v1 design made currency conversion opt-in. When enabled, fetch a rate table in the background, cache it separately, show its age, and use cached rates offline. Proposed refresh interval is daily. Never send queries or amounts. Show unavailable when no rate exists. Disabling the feature stops refreshes and currency results. Include feed selection, usage terms, cache freshness and an opt-in live refresh test in the currency milestone. Earlier personal builds can use fixtures. A working opt-in feed is part of v1 acceptance.

## Architecture and persistence

A Cargo workspace with shared Rust logic and thin platform integrations. Proposed boundaries are a query and session core, built-in application and calculator providers, platform adapters, persistence and configuration, and the GPUI shell. No dynamic loading, external executable protocol or generic plugin UI. Providers return typed data. Specialized views can be authored directly in Rust later.

GPUI 0.3 with GPUI Kit 1.2 is the chosen starting point. Use the actual InputState field. Keep OS window activation separate from text focus. Use native macOS bindings through objc2 and Windows APIs through Rust bindings. Validate global-hotkey against both platforms and keep a native fallback where needed. Separate event handling from background work. Run fast lookups from memory, cancel obsolete work, and reject results from stale query generations. Do not block typing on storage, network, indexing or unbounded arithmetic.

Use TOML only for preferences, aliases and exclusions. Proposed schema excerpt follows. The key names are provisional.

```toml
[appearance]
theme = "system"

[window]
display = "primary" # primary, focused, cursor

[search]
restore_timeout_seconds = 30
history_size = 50

[calculator]
output_locale = "system"
clipboard_locale = "system"
precision = 10

[currency]
enabled = false

[applications]
additional_paths = []
exclude = []

[aliases]
code = "Visual Studio Code"

[macos.aliases]
term = "Rio"

[windows.aliases]
term = "Windows Terminal"
```

Use platform-standard per-user directories. Proposed behavior is to generate a commented file once, validate platform-specific overrides over shared preferences and atomically reload changes. Keep the last working configuration on errors and give line-level diagnostics. Keep personal data outside source control.

Use redb for durable ranking statistics and exact-query associations. Keep indexes, icons and exchange rates rebuildable separately from preferences and learned data. Load a memory snapshot and queue transactional changes off the UI thread. A broken cache should trigger a rebuild. Preserve a damaged durable database for recovery and allow launching with learning temporarily disabled. Never log raw queries by default.

## Approaches and evidence

- **UI.** Mark selected GPUI with GPUI Kit after comparing both frameworks. It provides expressive composition, async entities and a real editor. Iced with wgpu on Mac and tiny-skia on Windows had the smaller measured footprint in the parity experiments. Iced remains a reference, not a second production frontend. Native Swift and Windows-specific UI implementations would duplicate work and conflict with the all-Rust choice.
- **Calculator.** The chosen hybrid gives Dash control of syntax while reusing numerical and date libraries. Fend and Numbat interpreted relative percentages differently and missed the clock grammar. Writing numerical primitives from scratch would add unnecessary maintenance.
- **Extensibility.** Keep first-party providers modular. An external plugin ABI, scripting runtime or declarative extension language would add compatibility obligations outside the intended scope.
- **Storage.** Mark chose redb for embedded Rust persistence. SQLite offers richer queries, and serialized files are easy to inspect. In-memory ranking needs neither SQL nor full-file rewrites.

The spikes below are evidence, not production code. The Windows GPUI Kit build used hardware Direct3D 11 and the macOS build used Metal. Startup, physical-key-to-pixel latency and energy use remain unmeasured.

- [macOS parity experiment](../../../spike/parity/README.md)
- [Windows experiments](../../../spike/windows/README.md)
- [Calculator evaluation](../../../spike/calculator/README.md)

## Regular integration and acceptance

Develop primarily on macOS and integrate on **both macOS and Windows throughout development**. Proposed cadence is a paired check on every runnable milestone, after platform-sensitive changes and before release candidates. Build from the same revision and lockfile. Record OS, toolchain, hardware, renderer, revision and any skipped checks. No automatic transfer of private files or public CI deployment is implied.

1. Run shared unit and integration tests on both hosts for grammar, precision, locale, time zones, ranking, configuration, database restart and offline operation. Use fixed clocks, rates and app fixtures.
2. Verify release builds with the real input field on each desktop. Test cold launch, repeated global shortcut, immediate first input, selection, editing, Escape, toggle, outside click, focus restoration, expiry, copy formats and modifier hints. Test conflicts and cleanup.
3. Check discovery, app identity, launching, focusing minimized and multi-window apps, reveal and best-effort new instance against real OS targets. Test display selection, scaling, fullscreen behavior, IME and keyboard layouts.
4. Compare recurring release measurements on the same host. Include hidden footprint and idle CPU, continuous typing, first input and warm reopening. Distinguish frame presentation from callback and focus timings. Investigate regressions against the GPUI Kit baselines. Do not turn early aspirational binary and memory targets into acceptance gates.

The builder can choose crate boundaries, internal types, search weights, parser implementation style, icon caching, redraw scheduling and test tooling. Revisit user-facing behavior with Mark if an OS limitation forces a change. Implementation follows the separately reviewed plan.
