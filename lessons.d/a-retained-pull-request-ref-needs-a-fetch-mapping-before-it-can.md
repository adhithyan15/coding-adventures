---
category: CI & GitHub Actions
---

# A retained pull-request ref needs a fetch mapping before it can serve as an upstream

This extends [the retained PR-head verification lesson](verify-the-retained-pull-request-head-after-github-deletes-a-merged-source.md): that lesson covers proving a squash-merged PR's head and exact reviewed contents after GitHub deletes its source branch. A main-only checkout has an additional Git configuration requirement before that retained ref can support ordinary local branch cleanup.

After PR #20411 merged, the server had automatically deleted its source branch
but retained `refs/pull/20411/head`. A direct fetch into
`refs/remotes/origin/pr-20411-head` made the commit available locally, but
`git branch --set-upstream-to=origin/pr-20411-head` still failed because that
name was not included in the remote's fetch mapping.

Add the explicit mapping and fetch again:

```sh
git config --add remote.origin.fetch +refs/pull/20411/head:refs/remotes/origin/pr-20411-head
git fetch origin
git branch --set-upstream-to=origin/pr-20411-head <local-branch>
```

Then normal `git worktree remove`, `git worktree prune`, and `git branch -d`
can preserve the published local history without force deletion or recreating
the server branch. For PR #20411, the reviewed head was `27e…`, the merge
`72bb…` was on main, and the two reviewed file blobs and modes matched.
