### CI toolchain fixes

- `tests/hostile_release.rs` found the `worst_case` example by climbing exactly two directories from the
  test binary. Cargo 1.100's build-dir layout (used on CI) puts test binaries in
  `release/build/hnl-builder/<hash>/out/`, so the release envelope tests could not start there. The test now
  walks up to the first ancestor holding `examples/worst_case`, which both layouts reach.
- `issue_id` used `AtomicU64::fetch_update`, deprecated in newer toolchains (and `-D warnings` makes that a
  clippy error), while its replacement `try_update` is missing from older ones. It is now a hand-written
  compare-and-swap loop with the same never-wraps rule; the existing exhaustion unit test still covers it.

