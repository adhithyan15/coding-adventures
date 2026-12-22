---
category: CI & GitHub Actions
---

# The build tool's progress-bar total is the whole plan, not the affected set

**What went wrong.** PR #21934's Windows build log showed progress such as
`6399/6467 Building: ...`. I reported that 6,467 packages, about 99.5% of the
repository, were "affected" and being rebuilt. That was wrong:

- **The denominator is every package in `build-plan.json`.** Unaffected
  packages are counted as they are skipped.
- **The real affected set is in the detect job's log.** The line was
  `Git diff: 4 packages changed, 985 affected (including dependents and
  prerequisites)`.
- **What Windows built.** The distinct names on `Building:` lines show that
  Windows built 879 packages.

**What to do.**
- For the size of a change, read the detect job's `Git diff: ... affected` line.
- For what one OS leg actually built, count the distinct names on its
  `Building:` lines.
- Never use the progress denominator for either.
- For a package's dependents, compute the reverse closure over
  `-emit-kiln-graph`'s `deps` and `dev_deps`.
