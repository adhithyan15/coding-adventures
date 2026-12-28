---
category: Rust
---

# Any change to the Rust workspace Cargo.lock must refresh the SafeX profile's lockfile pin in the same PR

**Superseded.** SAFEX16 no longer pins input identities, so a `Cargo.lock`
change needs no edit to the SafeX helper or spec. Do not follow the steps below;
they are kept as history. See
[the replacement lesson](a-hand-kept-fingerprint-of-a-shared-file-such-as-a-lockfile.md).

PR #22443 gave `chief-of-staff-net-fetch` three new dependencies, all test-only or already in the workspace. That added three lines to `code/packages/rust/Cargo.lock`. Every local check passed. Then the `SafeX Rust full qualification` job failed in preflight with `pinned profile input identity mismatch: code/packages/rust/Cargo.lock`, and the CI gate went red. The cause: `code/scripts/safex_rust_qualification.py` pins the Git blob of the shared workspace lockfile in `EXPECTED_INPUT_IDENTITIES`. Any lockfile change, from any package, therefore invalidates the pin, even though the regex-engine code that SafeX qualifies did not change.

The fix:
- Set the helper's `Cargo.lock` `git_blob` to `git rev-parse HEAD:code/packages/rust/Cargo.lock`.
- Append a matching record (Git blob and SHA-256) to the identity section of `code/specs/SAFEX16-rust-qualification-ci-profiles.md`.
- Confirm the result with `identity_errors({k: file_identity(root, k) for k in EXPECTED_INPUT_IDENTITIES})`, which returns an empty list.

Before pushing any Rust change, run `git diff origin/main...HEAD --stat -- code/packages/rust/Cargo.lock`. If the lockfile changed, refresh the pin in the same PR. When several PRs that touch the lockfile are queued, each one must re-derive the pin after rebasing onto the PR merged before it.
