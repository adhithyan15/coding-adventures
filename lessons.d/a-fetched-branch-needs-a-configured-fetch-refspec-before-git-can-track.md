---
category: Repo policy / workflow reminders
---

# A fetched branch needs a configured fetch refspec before Git can track it

In a single-branch clone, `git fetch origin source:refs/remotes/origin/archive` can create a remote-tracking ref without adding that ref to `remote.origin.fetch`. A later `git branch --set-upstream-to=origin/archive local-branch` may then fail with “not a branch,” even though `origin/archive` resolves.

Add the exact ref to fetch configuration before setting upstream:

```bash
git config --add remote.origin.fetch '+refs/heads/archive:refs/remotes/origin/archive'
git fetch origin
git branch --set-upstream-to=origin/archive local-branch
```

After validating the archived commit and removing the local branch, remove only the temporary fetch refspec if it is no longer needed. Check `git config --get-all remote.origin.fetch` first so the existing main-only configuration is preserved.

A later warehouse release guard assumed `git fetch origin --prune` populated a
new origin/warehouse reference. This checkout intentionally fetched only main,
so the guard failed before release although `ls-remote` confirmed the reviewed
warehouse SHA. Fetch the exact branch into an explicit remote-tracking ref,
then compare its full SHA/tree; do not infer remote absence from a missing local
tracking name or widen the repository's configured fetch set unnecessarily.
