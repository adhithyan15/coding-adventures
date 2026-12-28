---
category: Cross-platform & Windows BUILD_windows
---

# A test helper whose only callers are cfg(unix) tests fails the Windows build, so give it a portable caller first

**What went wrong.** Two Rust packages added hardening tests that only make
sense on Unix (a symlink, a FIFO, a POSIX shell trap script) and gated each
test with `#[cfg(unix)]`. The helpers those tests call were left ungated:
`scratch` and `SCRATCH_SEQ` in `content_addressable_storage` (#21409), and
`Hostile::tripped`, `Hostile::mkfifo`, `FETCH_REFUSED`, `failed_on_missing`,
`partial_clone_with_trapped_upload_pack` and three imports in
`build-tool`'s `gitexec_tests.rs` (#21858). On Windows every caller vanished,
so `-D warnings` rejected the helpers as dead code and the whole test crate
stopped compiling. That hid every *other* test in the crate on Windows too.

PR CI never saw it: those PRs ran no Windows Rust job. Only the daily
cross-OS full build did, and it stayed red for days (tracking #22497).

**Fix.**
- Where a portable test could use the helper, add one that runs on every
  platform. `object_open_reads_regular_files_and_refuses_missing_ones` tests
  the documented plain-open fallback on Windows and the hardened open on
  Unix, and keeps `scratch` alive everywhere.
  `bounded_entry_points_answer_in_full_when_nothing_blocks` does the same for
  the `_within` entry points and `DIFF_TIMEOUT`.
- Only where every caller is inherently Unix-only (FIFOs, POSIX shell traps)
  does the helper carry `#[cfg(unix)]`, with that reason in a comment beside
  it.
- Never `#[allow(dead_code)]`: the lint is what found the mismatch.

**Do differently.**
- When you add `#[cfg(unix)]` to a test, list what it calls. Anything that
  test is now the only caller of needs a portable caller or the same gate.
- Check before pushing, without a Windows machine:
  `rustup target add x86_64-pc-windows-gnu` and then
  `RUSTFLAGS="-D warnings" cargo check --tests --target x86_64-pc-windows-gnu`.
  That proves the code compiles there. It does not prove that any test passes
  there (see the lesson on stale `cfg(not(windows))` guards).
