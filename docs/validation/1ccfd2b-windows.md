# Classic panel on Windows

Revision `1ccfd2b`, Cargo.lock SHA-256 `c2c669d05b8be9acaee6a3371bafae4eb62b34af9a9cb6d6a94e76b74cd6cfd9`. Same [host, toolchain and renderer](7a0446d-windows.md). Patch and lock checksums, formatting, 16 locked workspace tests and optimized build passed. Two 2560 × 1440 displays were available. The primary at 100% was exercised. Mixed DPI remains untested.

The native client measured 600 × 72 empty, 600 × 424 expanded and 600 × 336 after narrowing the sample results. Outside click and the actual 30-second expiry passed.

**The original desktop suite failed twice** at focus.rs line 115 granting permission to a newly spawned child before it was ready. A separate diagnostic copy waited for readiness. Granted activation, repeat activation, ungranted click recovery, Escape, restoration and shortcut release then passed. This diagnostic result still requires a repeat on the corrected shared test.
