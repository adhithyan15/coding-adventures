---
category: Repo policy / workflow reminders
---

# Small medical research changes must use sparse worktrees before checkout

### Failure

Two concurrent default worktree checkouts tried to materialize a 425,583-file
repository on the shared CPU-training machine. One failed with `No space left
on device`; available space briefly fell to roughly 517 MiB. The partial
generated checkouts were recovered, but this unnecessarily endangered the next
atomic model checkpoint. See issue #23886. No research asset was a cleanup target.

### Prevention

Inspect storage before allocating and serialize large shared allocations.
Create worktrees with `git worktree add --no-checkout`, set explicit sparse
paths, then check out. Cone mode can still materialize a huge specification
directory; inspect its size and use narrow non-cone patterns when needed.
Preserve at least 2 GiB free plus the actual upcoming checkpoint requirement.
Never delete active checkpoints, original corpora, accepted/rejected models or
the primary worktree to make room. Verify failed partial checkout identities
before removing only regenerable outputs, and record active-run integrity
separately. A recovered worktree is not proof that training remained healthy.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
