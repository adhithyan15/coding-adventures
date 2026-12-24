---
category: Testing & coverage
---

# The macOS 'ignores grafts' failures are explained by a cyclic graft

**What went wrong.** #22505 concluded that the macOS runner's git 2.56.1
"does not read `info/grafts`", and a lesson and tests were written around
that: the negative control became conditional, so it could SKIP. The claim
is in "A negative control must first observe that the attack works". The
evidence did not support it. The graft in those tests was `base X` with X a
child of base, a cycle (see "A graft that makes two commits each other's
ancestors"), and the cycle explains the failures. It is not proven wrong:
only a Linux build of 2.56.1 was tested, not the macOS binary.

**Evidence (#22524).** Git 2.56.1 built from source on Linux, the history
`P <- base <- X <- HEAD`, and every assignment of three commit timestamps to
the four commits (81 runs):

- cyclic graft `base X`: `rev-list --parents` showed the graft every time.
  `git diff base...HEAD` was fooled 66 times and gave the honest two-file
  answer 15 times, the latter when X was dated after base.
- acyclic graft `base X` plus `X P`: fooled all 81 times.

The honest answer with `rev-list` showing the graft is what macOS reported.
Git 2.43 never gives it: the same cycle there is fooled or exits 128. So the
symptom depends on both the git version and the second each commit landed
in, which is why one macOS job passed and then failed the same test.

**Not verified.** No macOS log after the DAG fix ran a grafts test. The
evidence is the same git version built on Linux, so a macOS build that does
ignore grafts is still possible.

**What to do differently.**
- Before blaming a platform's tool, reproduce with the same version and pin
  `GIT_AUTHOR_DATE` and `GIT_COMMITTER_DATE` across several orderings.
- A negative control that cannot be set up should fail unless the runner
  opts out (`BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS=1` here). A SKIP or a
  warning is invisible in a passing run.
- Give the probe that decides this a clean environment: an inherited
  `GIT_GRAFT_FILE` disarms the trap.
