---
category: CI & GitHub Actions
---

# A two-tip diff does not predict a three-way merge result

`git diff feature..origin/main` describes differences between the two tips; it
does not show what a merge will keep. During S0's mainline repair, that diff
showed upstream without the adaptive PR-shard code, which was mistaken for
evidence that merge would delete it. `git merge-tree feature origin/main`
showed the actual three-way result: S0's additions and S17's independent Go
changes both survived. Inspect the merge base and merge-tree result before
claiming a merge drops behavior or restoring code manually. This prevents
unnecessary conflict resolution from reintroducing obsolete or duplicate
implementation.
