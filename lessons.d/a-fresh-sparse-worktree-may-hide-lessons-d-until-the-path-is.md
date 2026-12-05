---
category: Repo policy / workflow reminders
---

# A fresh sparse worktree may hide lessons.d until the path is explicitly added

`git worktree add` inherits the repository's sparse-checkout definition. A
tracked path can therefore exist at `HEAD` while being absent from the new
worktree, and a direct read reports a misleading `No such file or directory`.
Before declaring required guidance missing, inspect `git sparse-checkout list`
and `git ls-tree -r --name-only HEAD`; when the path is tracked but hidden, add
that exact path with `git sparse-checkout add lessons.d` and then read it.

The same applies to an established primary checkout: a repository-root `rg`
can report `lessons.d` missing even while `origin/main` tracks it. Preserve the
user's sparse checkout and inspect through `git show` or a full sibling
worktree instead of assuming the tracked directory is absent.

For package changelogs, do not infer a package's convention from `find` in a
sparse worktree. Check `git ls-tree -r --name-only HEAD <package-path>` for a
tracked `CHANGELOG.md` or `CHANGELOG.d/_meta.md` before creating a new file. If
the tracked shard entry point exists, add a shard in that directory; if a
tracked direct changelog is hidden, restore/read its `HEAD` bytes before adding
the new entry and confirm the diff contains no accidental deletions.
