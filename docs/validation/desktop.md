# Desktop acceptance

Use an unlocked, attended desktop. Run one suite at a time and leave the keyboard and pointer alone while the witnesses are active. Close other test residents first. The harness requires Control + Option/Alt + Shift + J and K to be free. If macOS event posting is unavailable, record the blocked run. The test only checks existing permission. Leave system bindings and permissions unchanged.

```sh
cargo test -p zackig --release --test desktop -- --ignored --test-threads=1
cargo test -p zackig --release --test action_witness -- --ignored --test-threads=1
```

These custom harnesses keep the UI on the main thread. Look for `desktop_round_trip passed` and the native action witness success message. Without `--ignored` the interactive checks do not run. The deliberate occupied binding produces expected shortcut diagnostics.

The desktop test runs the real resident window and editor with a temporary profile, fixed app catalog, in-process copy destination and no live rates. The global shortcut and a position-checked outside click use OS events. The first edit follows observed keyboard focus. On macOS, the first edit and Escape use normal system keyboard routing. The driver checks that the original app stays in the foreground and keeps its main window while the launcher receives keyboard input. Other synthetic text keys target the launcher process. Windows grants the initial activation from a foreground witness and separately attempts ungranted conflict recovery. A denied copy is injected. Marked text and commit use the editor input protocol. Formatted Enter uses GPUI dispatch. Result checks wait for the selected row and GPUI frame callbacks, which do not measure screen presentation.

The driver compares editor text with the session while hidden before and after the default 30-second expiry. It moves the sole portable target after selection, checks that Enter leaves the query available, restores the executable and retries. The copied test executable reports which of its two windows became key. The separate action witness covers minimization, another instance and restart. macOS ordinary activation only guarantees application-level targeting.

## Manual checks

Record each result or skip with revision, lockfile hash, OS, toolchain, hardware, renderer and scale. Use only disposable targets and an isolated account/profile. Keep personal queries, paths and clipboard contents out of the notes.

- [ ] From each of two windows, physically summon and immediately type. Test held shortcut, repeated dismissal, Right, selection replacement, history, shortcuts for visible rows and modifier hints on press and release.
- [ ] Try a second keyboard layout and native IME candidate selection, cancellation and commit. Verify Enter during composition does not launch or copy.
- [ ] Check primary, focused and pointer placement on mixed-scale displays, unplug a display, and repeat with a fullscreen target. Confirm the field stays still as results grow.
- [ ] Verify Escape, toggle, copying and outside clicks with multiple windows and minimized targets. Check reveal and new-instance behavior against the disposable app.
- [ ] On already provisioned macOS profiles compare unavailable or denied Accessibility with opted-in precise control. Check ordinary activation and no permission prompt. On Windows record whether foreground policy denied activation and whether clicking the panel recovered focus.
- [ ] Check the actual default shortcut on a disposable account, including first-launch conflict recovery, without changing OS bindings. Confirm tray/menu quit releases it.
- [ ] Open **Licenses** from the launcher and from the menu bar or tray. Check that the Zackig and third-party texts are readable offline, then return to the search and continue typing.

These manual checks remain unverified unless a host report records them. An injected copy failure does not establish OS permission behavior.
