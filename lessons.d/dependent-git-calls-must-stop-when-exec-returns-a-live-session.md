---
category: Repo policy / workflow reminders
---

# Dependent Git calls must stop when exec returns a live session

While assembling the VER35 floor branch, the orchestrator awaited an exec
response for the spec cherry-pick but then started the implementation pick
before the first command's final exit. The first commit hit `index.lock`;
the second refused to overwrite the staged spec. Both real exits were
collected, and status confirmed the original spec remained staged with its
original CHERRY_PICK_HEAD. Continuing that pick committed the spec, then the
implementation pick succeeded. No lock was removed or staged work discarded.

Use a longer initial wait for large-repo Git mutations and explicitly guard
every dependent chain: print the exec result, and if it contains a session id,
stop that script before its next command. Poll the session to a final successful
exit before proceeding. A prose reminder alone had not prevented recurrence;
the orchestration needs this explicit branch.

Apply the same rule to `git status`: it can refresh and lock the index even
though its purpose is inspection. A later main merge also raced a yielded
status call during this assembly and refused the lock; collecting status's
final exit before retrying made the normal merge succeed. Batch reads only
when their results are not prerequisites to the next mutation, and stop the
batch's script if any relevant command is still running.

The same race recurred while preparing VER35bj: a yielded merge/status chain
was followed by staging the new spec. Git refused index.lock safely. Collecting
the first successful exit before retrying committed only the intended spec; no
lock was removed. Guard even commands whose early output says up to date.
