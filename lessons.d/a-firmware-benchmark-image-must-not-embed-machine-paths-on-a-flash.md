---
category: Compiler / VM / language pipeline
---

# A firmware benchmark image must not embed machine paths: on a flash-cached MCU they move hot data and change the measurement

**What happened.** Two ESP32 live images of identical code (same
`.flash.text` size, dispatch loop at the same address) measured `mix` 3,946
and 2,821 cycles per GPIO write, each perfectly repeatable over its trials.
The only difference was the checkout path: Rust keeps absolute source paths
in panic-location strings (and rebuilds `core` from source for the ESP32, so
`~/.rustup/...` paths too). A path 57 characters shorter moved
`.flash.rodata` by 160 bytes, and the interpreter's match jump tables with
it. The ESP32 fetches code and read-only data through one flash cache, so
that shift changed the per-write cost by 40%. The Uno R4 image also held its
build directory, via the core's `-DPROJECT_NAME`.

**How it was found.** A run disagreed with an earlier run of nearly the same
code. `nm -S` showed identical code sizes and addresses; `size -A` showed
`.flash.rodata` differing; the `l32r` literal feeding the dispatch `jx` gave
the jump table's address in each image; `strings` on the images showed the
paths. (A first padding experiment proved nothing: the pad file was created
at the wrong path and never compiled. Check that the variable you manipulate
actually moved, here the loop and jump-table addresses, before reading the
results.)

**Fix.** `build.sh` remaps `$HOME`, the repo and each toolchain sysroot
(`--remap-path-prefix`), passes `-ffile-prefix-map` where GCC supports it
(GCC 8+), overrides the Uno core's `PROJECT_NAME`, sets `SOURCE_DATE_EPOCH`,
and refuses any image that still contains `$HOME`, the repo path or the
output directory.

**Do differently.**
- Treat the image, not the source, as the thing measured: record its hash and
  section sizes, and make it independent of the machine before quoting a
  number.
- On a cached-flash microcontroller, a result can move with layout alone.
  Measure that sensitivity (shift read-only data and code by small offsets)
  and report it next to the result.
- Cargo derives path crates' IDs from their location, which can still change
  generic sharing (seen on the Uno R4: one 28-byte instance). Stable Cargo
  cannot override it; record it as a limit.

