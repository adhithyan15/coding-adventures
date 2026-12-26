---
category: Repo policy / workflow reminders
---

# A queued branch ref can lag its reviewed head, so check the ref against the recorded head before merging or pushing

When work waits in a push queue, the commit that was reviewed is recorded by
hash, but the branch name may not point at it. Review fixes can be committed
on an agent's own `worktree-agent-*` branch or in a worktree that is removed
afterwards, and the named branch then stays on an earlier commit.

For A4 (#22227, PR #22635), the queue recorded the reviewed head
`92ca532bb08`. `claude/assurance-a4-flatten` still pointed at `b5ad85427a6`,
three rounds of review fixes earlier. Re-adding a worktree from the branch name
and merging main onto it began on the wrong commit. It was caught only because
the first `git log -1` printed a hash that did not match the queue. Pushing
would have shipped an unreviewed older version under a reviewed PR.

### What to do instead

- Before `git worktree add` from a queued branch, compare
  `git rev-parse --short <branch>` with the recorded head.
- If the branch is behind, check `git merge-base --is-ancestor <branch> <head>`,
  then `git merge --ff-only <head>`. Never merge or push from the stale ref.
- If the recorded head is not a descendant of the branch, stop and work out
  which is the reviewed work before doing anything else.
- Record queued work as "branch @ hash", and check both before pushing.
