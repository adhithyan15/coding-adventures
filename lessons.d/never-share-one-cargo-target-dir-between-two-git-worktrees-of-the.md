---
category: Rust
---

# Never share one CARGO_TARGET_DIR between two git worktrees of the same workspace

**What happened.** Disk was tight, so two agents fixing different issues in two
worktrees (`cos-next7`, `cos-next8`) were pointed at one shared
`CARGO_TARGET_DIR`. Cargo names a path dependency's artifacts by package
name, version and features, not by its source directory, so both worktrees'
`chief-of-staff-daemon-secret-file` mapped to the same files. One agent's
build was replaced by the other's between steps, and the build reported
errors such as "no `open_public_material` in the root" and "can't find
crate". The agent touched sources and retried until the build was clean, but
a pass or a fail from that directory proved nothing about either branch.

**Fix.** Give each worktree its own target directory (its default
`code/packages/rust/target`). Re-verify each branch there before pushing. To
save disk, delete the target directory of a worktree whose PR now needs only
CI: it is gitignored and can be rebuilt.

**Do differently.** A shared target directory is safe only for builds of the
same source tree. When disk is short, run fewer builds at once or free idle
target directories; do not share one target directory between checkouts.
