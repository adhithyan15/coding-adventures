---
category: Repo policy / workflow reminders
---

# A sparse worktree path must be checked against Git's tree before claiming the package is absent

While auditing the current-main TCP dependency graph, the sparse checkout did not
materialize `code/packages/rust/board-vm-tcp`. I incorrectly treated that
working-tree absence as proof the crate did not exist. The current `origin/main`
tree contains it: `git ls-tree` reports the package, and `git show
origin/main:code/packages/rust/board-vm-tcp/Cargo.toml` identifies it as the
host-side TCP transport/client. The sparse patterns had simply excluded it.

Before saying a path or package is absent, check the ref's Git tree/object, not
just the sparse filesystem. Use `git cat-file -e <ref>:<path>` or
`git ls-tree -r <ref> -- <path>`; use `git show <ref>:<path>` to inspect its
contents without materializing it. If more source context is needed, add only
the relevant path to sparse checkout. Distinguish “not present in this ref”
from “not present in this worktree view,” and do not base dependency or design
claims on the latter.
