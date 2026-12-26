---
category: Repo policy / workflow reminders
---

# A second git fetch overwrites FETCH_HEAD, so merge or record the first fetch before running another

`git fetch origin <branch>` writes the fetched tip to `.git/FETCH_HEAD`, and
every later fetch rewrites that file, even a fetch of an unrelated ref in the
same command sequence.  While preparing the Ingot-4 Tiny Tapeout package PR
(#22269), the recipe "`git fetch origin <branch> && git merge FETCH_HEAD`" had
a second fetch (of `main`, to compare against) run between the two steps, so
`FETCH_HEAD` named `main` rather than the branch that was meant to be merged.
Nothing failed loudly: the merge simply took a different commit than intended,
and it was only caught by comparing the PR diff before pushing.

### What to do instead

- Fetch into a named ref and use that name:
  `git fetch origin <branch>:refs/remotes/origin/<branch>` and then
  `git merge origin/<branch>`.
- If you must use `FETCH_HEAD`, capture it at once
  (`sha=$(git rev-parse FETCH_HEAD)`) and use `$sha` from then on.
- Before pushing a merge, check its second parent
  (`git log -1 --format=%P`) is the commit you meant to merge.
