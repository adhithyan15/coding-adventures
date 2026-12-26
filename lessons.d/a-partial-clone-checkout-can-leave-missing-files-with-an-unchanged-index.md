---
category: Repo policy / workflow reminders
---

# A partial-clone checkout can leave missing files with an unchanged index

A failed merge in a sparse partial clone can leave selected tracked files absent
from the worktree while `HEAD` and the index remain unchanged and `MERGE_HEAD`
does not exist. Do not infer merge state from the missing files or a partial
status view. Re-read the full top-level, branch, `HEAD`, index, `MERGE_HEAD`,
unmerged paths, and worktree status after every failed mutating command.

If exact source blobs are still present in the index and no local edits were
lost, restore only those verified paths from the exact source commit. For a
missing promisor object, identify the full object ID and path, fetch the blob
from the authoritative public source, verify its byte count and Git object hash,
then write only that object to the local object store. Before retrying, check
availability of changed blobs under the selected sparse paths. Never repair a
partial checkout by changing promisor configuration, reconstructing unverified
bytes, or retrying a merge before the actual repository state is known.
