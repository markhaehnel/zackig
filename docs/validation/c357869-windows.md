# Application launcher on Windows

Revision `c357869`, Cargo.lock SHA-256 `ce1c148a846ece098b2d51b5d20b198ad394c3a9928e9fb8d9b5ca7bd5bc4228`. Same [host, toolchain, renderer and test setup](689f265-windows.md). Formatting, 26 locked workspace tests, and optimized build passed.

Patch and lock hashes verified. Native discovery failed three times at icon extraction. The Shell rejected a verbatim drive path with E_INVALIDARG. A separate diagnostic using the standard path to the same file succeeded, including removal and retention checks. The unmodified build failed. No installed apps were launched.
