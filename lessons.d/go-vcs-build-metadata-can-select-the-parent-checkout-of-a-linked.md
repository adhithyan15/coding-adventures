---
category: Supply chain & CI pinning
---

# Go VCS build metadata can select the parent checkout of a linked worktree

A final-build guard rejected a binary built from a clean linked worktree because
its embedded revision named the parent checkout. The installed Go 1.26.1 source
recognizes a Git root by a directory named `.git`; the linked worktree has a
`.git` file, so root discovery continued into the enclosing checkout. The build
succeeded, but that binary was not accepted as evidence for the intended commit.

Record the actual worktree HEAD, Git directory, module directory, tool version,
command, and build result. For this layout, scope `GIT_DIR` and `GIT_WORK_TREE`
only to the child build process, pointing to the existing linked worktree.
Require the resulting embedded revision to match the clean observed HEAD, and
retain both the rejected build metadata and the replacement build evidence.
These local records are source-binding observations, not authenticated origin.

Stop dependent orchestration when any prerequisite guard fails. A later export
step was mistakenly dispatched after the build-proof guard failed; it stopped
on the absent proof before executing the binary. Do not convert either failed
wrapper into a passing build or export claim.
