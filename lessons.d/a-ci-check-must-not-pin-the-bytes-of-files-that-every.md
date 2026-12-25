---
category: Supply chain & CI pinning
---

# A CI check must not pin the bytes of files that every unrelated PR edits

**What went wrong.** The SafeX Rust qualification preflight stored the exact
git blob of fourteen inputs, including the shared Rust workspace `Cargo.toml`
and `Cargo.lock`. Adding or re-wiring any crate therefore required editing the
same constant (and SAFEX16) in the same PR. Concurrent PRs conflicted on it,
passed locally and failed in CI, and main went red when two merges raced.

**The fix.** The stored pins were removed. The profile still runs with
`--locked` and checks its exact test inventories and domain counters. There is
nothing to refresh after a manifest or lock change.

**What to do differently.** A check should assert behaviour, or compare two
things that change together. Do not store an expected digest of a file that
unrelated work has to edit; record the observed digest as evidence instead.
