# Zackig Liquid Glass Implementation Plan

**Goal:** Bring the approved light and dark Liquid Glass mockups to the macOS launcher.

**Architecture:** Keep GPUI in charge of the editor, keyboard handling, and results. Place a native AppKit glass view under its transparent drawing surface. Share the configured appearance and animated reveal height between the two layers.

**Tech stack:** Rust, GPUI Kit, objc2, AppKit.

**Design:** The approved Zackig Liquid Glass light and dark mockups from the design conversation, and the launcher behavior in [the Zackig design](../specs/2026-12-29-zackig-design.md).

## Constraints

- Use regular native glass on supported macOS versions, and a solid light or dark treatment if unavailable or Reduce Transparency is active.
- Preserve the fixed search position, existing activation path, and system, light, and dark configuration values.
- Keep the Windows launcher on its Classic presentation.

## Implementation and verification

- [x] In `crates/zackig-platform/src/macos/window.rs` and `glass.rs`, install an `NSGlassEffectView` once behind the GPUI surface. Match its corner radius, appearance, and visible height to the GPUI panel.
- [x] In `crates/zackig/src/lifecycle.rs`, update native appearance on configuration reload and synchronize the backdrop with the existing reveal.
- [x] In `crates/zackig/src/panel_style.rs`, `panel.rs`, and `result_row.rs`, apply the approved light and dark material, selected row, and keyboard hints on macOS. Leave calculations, action routing, ranking, and scroll capacity under the existing logic.
- [x] Run the locked release workspace tests, macOS release build, and Windows target check. Run the macOS desktop round trip with native glass view assertions for appearance, radius, and top alignment.
- [ ] Compare the rendered launcher against both mockups. Native screenshot capture could not attach to the test popup.
