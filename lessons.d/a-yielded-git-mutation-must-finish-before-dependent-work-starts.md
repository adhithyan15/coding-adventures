---
category: Repo policy / workflow reminders
---

# A yielded Git mutation must finish before dependent work starts

During VER35j work, `git merge origin/main` returned a running session, but the
orchestrator advanced to staging/committing the new spec. The merge then failed
with `index.lock` because the dependent operation raced it. No lock was deleted
and no changes were discarded: collect the session's real exit status, let Git
settle, then retry the normal merge. It completed successfully.

Awaiting the tool call is not the same as awaiting its command when a session id
is returned. Stop dependent edits/staging/commits until the session has a final
successful exit code. Apply this to validators and fetches too; a yielded
operation is pending, not successful.
