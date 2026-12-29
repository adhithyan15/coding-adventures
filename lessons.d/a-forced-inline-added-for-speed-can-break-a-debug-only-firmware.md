---
category: Rust
---

# A forced inline added for speed can break a debug-only firmware link, so check debug flash when changing inlining

Board VM's `decode_next` and stack helpers were marked `#[inline(always)]` to
speed up a release-built interpreter. `inline(always)` is obeyed at
`opt-level = 0` too, so a debug build copied a 3 KB decoder into every caller.
The Uno R4's debug image grew from 170,584 to 250,724 bytes and no longer fit
its 245,760 bytes of flash. The firmware's `BUILD` builds that image in debug,
so every branch above the change was broken, and nobody noticed: the change
was measured in release only.

The fix is `#[cfg_attr(not(debug_assertions), inline(always))]`, which leaves
release output byte for byte the same.

When changing inlining in code that firmware links:

- Build the debug image as the `BUILD` file does, not only the release one.
- Compare flash use with `llvm-size -A` (rustup's `llvm-tools`). If the image
  no longer links, raise the flash length in a scratch copy and list symbols
  with `llvm-nm --print-size --size-sort` on both commits.
- When comparing commits, extract them with `tar -m` or give each its own
  target directory. `git archive` stamps files with the commit time, so Cargo
  can keep newer artifacts for older sources and report a size that is wrong.
