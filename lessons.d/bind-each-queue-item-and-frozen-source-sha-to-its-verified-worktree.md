---
category: Repo policy / workflow reminders
---

# Bind each queue item and frozen source SHA to its verified worktree before Git mutations

While preparing locked-open issue #22106, I selected the neighboring
`go-dir-lock-acquire-evidence` worktree for #22196. Its source was based on the
same frozen `157e810` predecessor, so a plausible diff did not expose the
targeting error. I merged current main there and staged two changelog
restorations. The coordinator detected the wrong target before any push and
retained the accidental merge and staged tree; the intended #22106 worktree
remained untouched.

Before each Git mutation, bind the issue, expected branch, literal worktree
path, and frozen source SHA in one check. Verify `git rev-parse --show-toplevel`,
`git branch --show-current`, and `git rev-parse HEAD` from that exact path,
then use both a literal `git -C <target>` and the matching tool workdir. For a
merge, also verify `MERGE_HEAD` before resolving files. Similar ancestors or a
remembered shell variable are not target identity.
