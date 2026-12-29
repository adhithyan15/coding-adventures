## [Unreleased]

### Fixed

- `rb_int2inum` is declared with an `isize` (`intptr_t`) parameter instead of `c_long`. Ruby's `rb_int2inum` takes an `intptr_t`; on 64-bit Windows (LLP64) `long` is 32 bits, so the upper half of the argument register was undefined and a negative value arrived as its unsigned 32-bit reading (`-494` became `4294966802`). `usize_to_rb` casts through `isize` accordingly. Found by the first Windows run of `font-parser-ruby`'s smoke test; every extension that returns a negative Integer through this binding was affected on Windows.

### Changed — `BUILD`/`BUILD_windows` build and lint instead of echoing

Both recipes were an `echo` ("compile-only crate").  They now run
`cargo build --release` and `cargo clippy --all-targets -D warnings` on every OS.
The crate has no tests of its own; its `rb_*` imports are exercised end to end by
font-parser-ruby's smoke test, which requires a real cdylib into Ruby.

