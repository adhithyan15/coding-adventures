---
category: CI & GitHub Actions
---

# A PR CI run that waits in the queue checks out a stale merge ref, so base-relative ratchets can blame it for files main deleted meanwhile

**Symptom.** PR #23425 touched three files in `microbenchmark`, yet "Repo-wide
metadata contracts" failed the legacy test-tooling ratchet, saying shards for
the `*-native` and `matrix-rust-napi` packages were "new relative to
origin/main". The PR had never touched them.

**Root cause.** The run was created at about 08:20Z but its jobs did not run
until about 10:38Z. The job checked out the merge ref as it stood earlier, while
`origin/main` was fetched later, after #22949 had deleted nine shards under
`code/specs/data/vitest-legacy/`. The stale tree still held them, so against the
newer base they looked like additions.

**Fix.** Merge current `origin/main` into the branch and push, which gives CI a
fresh merge ref. Re-running the old run would reuse the same stale ref.

**Next time.** When a base-relative gate names files the PR never touched, check
whether `main` deleted them after the run was created
(`git log --diff-filter=D origin/main -- <path>`) before debugging the PR.
