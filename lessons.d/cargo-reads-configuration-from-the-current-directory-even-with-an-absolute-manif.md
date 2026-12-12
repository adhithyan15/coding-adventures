---
category: Rust
---

# Cargo reads configuration from the current directory even with an absolute manifest path

The bounded CRC mutation test launches Cargo with an absolute repository
`--manifest-path` while its child process runs from a fresh temporary corpus
mirror. Cargo discovers `.cargo/config.toml` by walking upward from the
process's current working directory; it does not search the manifest's parent
directories. On Windows, that meant the test missed the canonical Rust
workspace config at `code/packages/rust/.cargo/config.toml` and resolved Git's
unrelated `link.exe` instead.

Before invoking Cargo from a detached test mirror, copy the exact Rust workspace
`.cargo/config.toml` into the mirror's `.cargo/config.toml`, and register that
source file as a selection and fallback-hash input for the consuming package.
Keep the existing manifest argument, current directory, timeout, and caller
tool overrides unchanged. Do not guess a sysroot, rewrite `PATH`, or use a
Cargo `--config` override that could supersede an explicit caller choice.
