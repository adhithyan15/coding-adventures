---
category: Repo policy / workflow reminders
---

# Materialize policy ledgers before qualifying a minimal sparse worktree

The R0d worktree intentionally checked out Rust source, scripts and top-level
specs without the large spec data tree. Dependency, CI-S17 and scoped monkey
policy checks could not read their ledgers. These were unavailable checks, not
passes; the first error logs were retained.

Materialize the exact third-party-dependencies, rust-build-tests and
monkey-patching ledger directories, verify their files exist, then rerun the
checks against the unchanged source. Keep sparse setup and dependent validation
joined by a successful guard. This Git version's `sparse-checkout add` inherits
the existing non-cone mode and does not accept `--no-cone`; that option belongs
to `set`. Do not copy a different branch's policy values or widen a ledger to
make an incomplete checkout appear qualified.

CI-S17 also needs the seven allow-listed native crate directories under Dart and
Wasm. Excluding those roots made existing findings look absent and incorrectly
suggested deleting their entries. Materialize the recorded roots, keep the
ledger unchanged and rerun: all seven remain findings. Sparse absence is not a
repository-wide removal or evidence that a ratchet can shrink.
