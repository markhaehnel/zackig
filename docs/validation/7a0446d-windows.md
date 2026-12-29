# Zackig input check on Windows

Revision `7a0446d`, Cargo.lock SHA-256 `1fe678a1361ce66830979f5c5fdf6061733905633f1ef899cb55e1fca891daf2`. Windows 11 Pro build 26300, Ryzen 7 9800X3D, 64 GB RAM, RTX 5080 with driver 32.0.16.2147, Rust and Cargo 1.100.1 MSVC. GPUI 0.3.0 and GPUI Kit 1.2.0 loaded Direct3D 11 and NVIDIA driver modules.

The Windows host verified the archive and lockfile hashes. Formatting, one locked workspace test and the optimized build passed. The release executable accepted the first key without clicking. Mouse selection and replacing a single interior character passed. This completes the Windows checks pending in the [Mac record](7a0446d-macos.md).
