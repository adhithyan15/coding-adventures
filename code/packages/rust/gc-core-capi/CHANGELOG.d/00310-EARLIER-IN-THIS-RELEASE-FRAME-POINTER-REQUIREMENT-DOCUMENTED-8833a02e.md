## Earlier in this release — frame-pointer requirement documented as enforced

- The `current_fp()` comment in `stack_scan.rs` no longer claims that frame
  pointers "hold under Rust's current x86-64-host defaults". A `--release`
  build omits them, and `rbp` then holds the caller's frame pointer or any
  value. `twig-aot` now builds this crate with `-Cforce-frame-pointers=yes`,
  and any embedder that registers stack maps must do the same.
  That is enough on SysV x86-64 and AArch64 only. On Windows x64, LLVM
  sets `rbp` with `lea rbp, [rsp+N]` even under the flag, so the precise
  walk is still unreliable there.

