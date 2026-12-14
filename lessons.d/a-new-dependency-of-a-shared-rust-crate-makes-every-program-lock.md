---
category: Workspace & package metadata
---

# A new dependency of a shared Rust crate makes every program lock file that pulls the crate in stale

**What went wrong.** A commit gave `code/packages/rust/ca-assurance-report` a new dependency, `rustix` (unix only), and updated the workspace `code/packages/rust/Cargo.lock`. Two standalone programs with their own lock files, `code/programs/rust/vos-link` and `code/programs/rust/vos-model-sat`, depend on that crate by path. Their locks were not updated, so `cargo test --locked` stopped `build (windows-2025)` with "cannot update the lock file ... because --locked was passed". Checking `cargo metadata --locked` in the workspace and in the one program being worked on did not catch it.

**The fix.** In each stale program I ran `cargo metadata` without `--locked` to add only the missing entries, then pinned any new version to the workspace's own (`cargo update -p errno --precise 0.3.14`). After that, `cargo metadata --locked` and `cargo test --locked --no-run` both pass.

**What to do differently.** After adding a dependency to a shared crate, check every standalone lock file, not just the workspace's:
`for l in $(git ls-files 'code/**/Cargo.lock'); do (cd $(dirname $l) && cargo metadata --locked --format-version 1 >/dev/null) || echo STALE $l; done`
Then update the stale ones without changing any existing pin.

**Follow-up.** `rustix` itself was then refused by the third-party dependency policy (it is not on `code/specs/data/third-party-dependencies/rust-allowlist.json`), so the crate moved to the approved `libc`; the program locks now gain only `libc`. Run `python3 code/scripts/third_party_dependency_policy.py check --ecosystem cargo --base-ref origin/main` before adding any crate.
