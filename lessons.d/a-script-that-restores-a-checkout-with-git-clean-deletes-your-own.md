---
category: Repo policy / workflow reminders
---

# A script that restores a checkout with git clean deletes your own uncommitted files in those paths

### What went wrong

For REPO01 1a, a throwaway script compared the old and new `doc-shard-cli`
on every registered document. It ran `--shard`, `--unshard` and injected
faults against the real checkout, and put each `.d/` directory back with
`git checkout -- <dir>` and `git clean -fdq -- <dir>`.

Two of those directories held changelog shards that the same branch had just
added and not yet committed. They were untracked, so `git clean` deleted
them. Nothing failed or warned; the loss showed up only when `git status`
was checked afterwards. They were rewritten from the session. The same run
also left a `.d/` replaced by a symlink, because a fault's restore step
raised before it finished.

### What to do

- **Commit before running anything that restores paths with git.** A local
  work-in-progress commit is enough. `git checkout` and `git clean` restore
  the committed state, and uncommitted work is exactly what they discard.
- **Assert the target paths are clean first**, including untracked and
  ignored files
  (`git status --porcelain --ignored -- <dir>` must print nothing), and
  refuse to run otherwise.
- **Inject faults into a directory the branch does not touch.** Choose the
  victim from paths with no local changes, not the package you are editing.
- **Make each fault restore itself in a `finally`**, by undoing exactly what
  it did, rather than relying on one shared `git clean` afterwards. A step
  that raises must still put the directory back.

