---
category: Repo policy / workflow reminders
---

# Initialize the Git index before applying a sparse checkout to a no checkout worktree

A worktree created with git worktree add --no-checkout has no populated index.
Setting sparse-checkout patterns alone left that index empty; status appeared
to stage deletion of the entire tree and Git refused a cherry-pick. No deletion
commit was made. After selecting the sparse cone, use git read-tree -mu HEAD
to populate the index and only the selected worktree paths, then confirm clean
status before cherry-picking. Bound diagnostic output: do not print hundreds
of thousands of synthetic deletion entries from an uninitialized index.

Whole-repository documentation scans also require owners outside the sparse
cone. Use the tool's supported explicit owner selector for the unchanged root
shards; ordinary unsharded package changelogs are not valid doc-shard owners.
The initial full scan failed on absent code/learning, and the attempted plain
package selector was correctly refused. Do not interpret missing sparse paths
as repository defects or claim a full-repository check passed.
