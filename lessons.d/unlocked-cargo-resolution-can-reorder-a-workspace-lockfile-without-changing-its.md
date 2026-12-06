---
category: Rust
---

# Unlocked Cargo resolution can reorder a workspace lockfile without changing its graph

The Board VM RESET client’s source-bound controller compares the checked-out
`code/packages/rust/Cargo.lock` bytes with the pinned Git blob. Its three Rust
BUILD commands use `--locked`, but the shard runs unrelated packages in
parallel. During the failing Ubuntu shard, `rust/board-vm-client` overlapped
`rust/warrant-grammar`, whose first command is an unlocked `cargo test -p`.
The controller caught a lockfile byte mismatch after the client’s Rust tests
had passed.

A bounded reproduction from the exact PR source used the CI-pinned Cargo
1.100.0 and the complete Rust workspace. Offline `cargo metadata --locked`
left the lock bytes unchanged; the same unlocked metadata resolution changed
only the order of `board-vm-browser`’s dependency strings. All package
identities, versions, checksums, and dependency sets stayed the same. This
shows that workspace resolution can rewrite tracked lockfile bytes even when
its dependency graph is unchanged. It is consistent with the concurrent
unlocked command, but does not prove which process wrote the CI file.

Keep the source guard byte-strict. Canonicalize the affected lock entry with
the pinned Cargo ordering, then check locked and unlocked resolution on the
isolated full workspace and verify the lock bytes both remain stable. Do not
infer a lock-writer race from package overlap alone; retain the pre/post lock
bytes and diff when diagnosing one.

Keep the regression useful after the lock is normalized: construct a different
permutation of the current dependency list, assert it is different, and confirm
the parsed dependency graph is the same before asking the real byte guard to
reject it. A negative control that hardcodes only the pre-fix list becomes a
no-op after the fix and can pass without exercising the guard.
