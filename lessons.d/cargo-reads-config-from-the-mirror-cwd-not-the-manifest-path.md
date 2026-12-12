---
category: Cross-platform & Windows BUILD_windows
---

# Cargo reads config from the mirror cwd, not the manifest path

The CRC oracle test copies its Warrant spec and generated fixture into a temporary mirror, then runs Cargo with `--manifest-path` pointing back to the Rust workspace. Cargo discovers `.cargo/config.toml` from the process working directory and its parents; it does not search beside a separate manifest path. On Windows the mirror therefore missed the repository's existing `rust-lld` linker setting and rustc selected Git for Windows' incompatible GNU `link.exe`, which rejected MSVC arguments while compiling build scripts.

Pass the canonical workspace `.cargo/config.toml` explicitly with Cargo's `--config` option. Treat that file as an exact build input: edits must select and change the checker package hash. A temporary-cwd Cargo probe with a rustc wrapper distinguishes config discovery from explicit config loading without requiring a Windows host.
