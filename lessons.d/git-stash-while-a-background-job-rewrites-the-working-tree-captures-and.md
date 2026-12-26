---
category: Repo policy / workflow reminders
---

# git stash while a background job rewrites the working tree captures and scrambles its state

### What went wrong

A hand-written mutation run was going in the background
(`mosaic-package-resolver`, #22352). For each mutant it wrote a mutated
`src/lib.rs`, ran the tests, and restored the original at the end. While it
ran, `git stash` was used to compare a TypeScript test against `main`.

The stash took the working tree as it stood: `lib.rs` was holding a mutant,
and it reverted `tests/budget.rs` to `HEAD`. Then three things went wrong:

- every mutant tested while the stash was out failed to compile, because the
  reverted test lacked a match arm. A run of "COMPILE ERROR" verdicts looks
  like a harmless skip, but none of those mutants had been tested;
- `git stash pop` refused, because the job had rewritten `lib.rs` again in the
  meantime;
- the stash held a mutant `lib.rs`. Popping it over the restored file would
  have committed a mutated resolver whose tests had passed earlier.

### What to do

- **Never stash, check out, reset or rebase while a background job reads or
  writes the working tree.** That includes mutation runs, formatters and
  watchers. Stop the job first, or compare against `main` in a separate
  worktree (`git worktree add`) or with `git show origin/main:<path>`.
- **Stop a job like this with SIGINT, not SIGKILL,** so its restore code
  (`finally`) runs. Then check that the file matches a known copy.
- **Back up what a background job rewrites before starting it** (a diff or a
  copy in the scratchpad). That copy is what proved `lib.rs` was intact here.
- **Treat a run of identical verdicts as a sign that the harness broke,** not
  as results. Rerun every affected mutant from the start.
