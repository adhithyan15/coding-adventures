---
category: Workspace & package metadata
---

# A version bump of a path crate must update every standalone program lock that depends on it

**What happened.** PR #21639 bumped `hnl-bricks-mem` from 0.1.0 to 0.1.1. The
bump updated `code/packages/rust/Cargo.lock`, and the workspace's
`cargo metadata --locked` passed.

Three standalone programs also depend on the crate through path
dependencies, and each has its own `Cargo.lock`:
- `code/programs/rust/hnl-verilog-votes`
- `code/programs/rust/ingot4-golden`
- `code/programs/rust/ingot4-proofs`

Those locks still said 0.1.0. The "Repo-wide metadata contracts" check
failed with `cannot update the lock file ... because --locked was passed`.

**Fix.** Change the version line in each standalone lock to match, then run
`cargo metadata --locked` in each program's directory.

**Rule.**
- Before pushing a version bump, a new dependency, or a crate rename, find
  every lock that names the crate:
  `git grep -l 'name = "<crate>"' -- '*Cargo.lock'`
- Run `cargo metadata --locked` in each of those directories, not only in
  the workspace.
