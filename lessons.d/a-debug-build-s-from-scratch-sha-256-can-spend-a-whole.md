---
category: Rust
---

# A debug build's from-scratch SHA-256 can spend a whole launch deadline hashing a binary: optimize hot crypto crates in the dev profile

`chief-of-staff-host`'s production composition test began failing with only
`BrokerLaunch`. #22682 moved the broker binary's re-hash from `start` onto the
relay thread, inside the host's bootstrap deadline (3 s in the test). A dev build
runs this repo's from-scratch SHA-256, and the `zeroize` calls it makes, at
opt-level 0: about 1.5 s for the 16 MB broker CI builds
(`line-tables-only`) on an idle 4-core box, over 4 s for the 45 MB one with full
debuginfo. So it passed on a quiet runner and failed on a loaded one. The fix is
`[profile.dev.package.<crate>] opt-level = 3` for both crates, not a longer
timeout.

- Moving work inside a deadline means measuring that work in the slowest build
  that runs under the deadline, which is the unoptimized one.
- `CARGO_PROFILE_DEV_DEBUG=0`, a common local disk saver, shrank that binary to
  3 MB and hid the failure. Reproduce with CI's `line-tables-only` or full debug.
- A `CARGO_TARGET_DIR` containing `..` makes these tests fail as `UnsafePath`
  instead. That one is the local setup, not the bug.
