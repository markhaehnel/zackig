# Classic panel on macOS

Revision `1ccfd2b`, Cargo.lock SHA-256 `c2c669d05b8be9acaee6a3371bafae4eb62b34af9a9cb6d6a94e76b74cd6cfd9`. Same [host, toolchain, renderer and isolated setup](3223468-macos.md). Formatting, 16 locked workspace tests, optimized build and MSVC type check passed.

The release focus test passed on one 2× display. Empty and conflict panels measured 600 × 72 logical pixels. Eight visible sample rows yielded 600 × 424. First edit, replacement, Right, actual hidden expiry, Escape, toggle, outside click, three repeats, duplicate rejection, unregistration and conflict recovery passed.

Physical mixed-monitor testing was unavailable. Unit tests covered negative origin at 150%, small areas and primary fallback. Focused display mode approximates the focused window using the front application's first visible ordinary window.
