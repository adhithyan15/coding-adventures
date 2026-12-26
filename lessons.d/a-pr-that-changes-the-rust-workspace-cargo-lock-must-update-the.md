---
category: Supply chain & CI pinning
---

# A PR that changes the Rust workspace Cargo.lock must update the SafeX pinned blob in the same PR

**Superseded.** SAFEX16 no longer pins input identities, so a `Cargo.lock`
change needs no edit to the SafeX helper or spec. Do not follow the fix below;
it is kept as history. See
[the replacement lesson](a-hand-kept-fingerprint-of-a-shared-file-such-as-a-lockfile.md).

**What went wrong.** PR #22356 made `mosstyle-compiler` depend on
`moslayout-compiler`, which added one line to
`code/packages/rust/Cargo.lock`. The `SafeX Rust full qualification` job
then failed its preflight with `pinned profile input identity mismatch:
code/packages/rust/Cargo.lock`. `code/scripts/safex_rust_qualification.py`
pins the exact git blob of every profile input in
`EXPECTED_INPUT_IDENTITIES`, the whole workspace lock included, so any
change to the lock trips it. A change to the lock also selects the job,
so it runs on such a PR whatever crate the lock change is for.

**The fix.** In the same PR, set the lock's `git_blob` in
`EXPECTED_INPUT_IDENTITIES` to the new blob
(`git rev-parse HEAD:code/packages/rust/Cargo.lock`), and check it with
`python3 code/scripts/safex_rust_qualification.py preflight`. Earlier PRs
did the same (for example #22075).

**What to do differently.** Whenever a commit changes
`code/packages/rust/Cargo.lock`, run the SafeX preflight before pushing.
Outside CI, `test_safex_rust_qualification.py` also reports `rustc is
not the pinned 1.100.0 toolchain` for two tests when the local toolchain
differs. That part is environmental, not this failure.
