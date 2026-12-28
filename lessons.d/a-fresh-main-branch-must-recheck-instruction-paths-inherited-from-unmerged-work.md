---
category: Repo policy / workflow reminders
---

# A fresh-main branch must recheck instruction paths inherited from unmerged work

A new main-based compiler branch ran package formatting from the monorepo root
and Cargo correctly refused before formatting. A formatting-lesson path recalled
from another unmerged worktree was also absent on this branch. The same physical
worktree directory did not imply that its former branch's files were inherited.

Read the actual instruction/category files after switching branches and resolve
lesson paths with `rg --files`. For this repository pass
`--manifest-path code/packages/rust/Cargo.toml` or work from that workspace's
directory. Do not infer tracked-file existence from an earlier branch or a
compressed handoff; preserve prior branch artifacts through their immutable
commits instead.
