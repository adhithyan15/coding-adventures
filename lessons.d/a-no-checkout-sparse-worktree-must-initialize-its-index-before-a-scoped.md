---
category: Repo policy / workflow reminders
---

# A no-checkout sparse worktree must initialize its index before a scoped commit

`git worktree add --no-checkout` left the index representing the full parent tree while the
working directory was empty. Adding sparse paths and checking out only those paths made the
selected files available, but every omitted tracked path still looked deleted. A commit made
from that state recorded tens of thousands of deletions alongside the intended package change.

Before every commit in a sparse worktree, inspect `git diff --cached --name-status` and its
file count; verify the staged paths are exactly the intended scope and that no unrelated
deletions are present. A zero checkout is not a usable implementation worktree just because
the requested source directory can be read. If the index is suspect, preserve only the scoped
patch and any new files outside the worktree, keep a local recovery ref to the bad commit, and
recreate a normally initialized worktree from the intended parent before reapplying the patch.
Do not repair an unpublished mass-deletion commit by adding a restoration commit on top.
