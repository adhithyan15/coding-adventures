---
category: Cross-platform & Windows BUILD_windows
---

# A Rust helper used only inside a target_os gate must carry that gate too

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
---
category: Cross-platform & Windows BUILD_windows
---

# A Rust helper used only inside a target_os gate must carry that gate too

Windows Clippy with `-D warnings` rejected the SafeX receipt example because
`Stdio`, `Instant`, and `CaptureBuilder` had no active uses off Linux. The
process runner and every capture-helper call site were already guarded by
`#[cfg(target_os = "linux")]`, but their supporting imports and type remained
compiled on Windows.

Add the same target gate to imports, structs, and implementations used only by
the gated code. Check all call sites before choosing the gate. Keep the
non-Linux wrapper's explicit `Unknown` refusal intact, and do not suppress the
unused or dead-code lints: they catch mismatches between platform branches.
