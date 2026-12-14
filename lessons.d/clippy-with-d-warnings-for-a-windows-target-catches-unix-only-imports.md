---
category: Cross-platform & Windows BUILD_windows
---

# Clippy with -D warnings for a Windows target catches unix-only imports before CI does

**What went wrong.** `ca-assurance-report/tests/test_hardware_files.rs` imported `read_regular` at the top for every platform, but only the `#[cfg(unix)] mod links` tests call it. On `build (windows-2025)` the import was unused, `-D warnings` turned that into an error, and the package failed. Linux runs never see it. This was the second Windows-only failure in this stack in one day; the first was a control-character file name.

**The fix.** The import is `#[cfg(unix)] use ...::read_regular;`.

**What to do differently.** Before pushing a Rust change with any `#[cfg(unix)]` code, run clippy for a Windows target locally:
`rustup target add x86_64-pc-windows-gnu`, then `cargo clippy --all-targets --target x86_64-pc-windows-gnu -- -D warnings`.
It type-checks without a Windows linker and catches unused imports, dead helpers and missing `cfg` gates. Put imports and helpers used only under a `cfg` inside that `cfg`.

