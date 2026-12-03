---
title: A green PR is not a mergeable PR
date: 2026-12-06
excerpt: Armed auto-merge, every check green, and the PR still sat for a day. Why a pull request's check marks do not answer the question you care about, and what we learned from the CI queue.
---

# A green PR is not a mergeable PR

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

When many agents open pull requests against one main branch, the interesting
failures stop being in the code. This post covers two of them: a PR that was
green and stuck for a day, and a CI system that spent most of its wall-clock
time waiting.

## Fourteen of fifteen

In early September 2026 we ran a batch of fifteen human-language PRs. Fourteen
merged on their own. The fifteenth, #13815, declared romanization for 70 Hindi
headwords and was the largest single metric move of the batch (load-bearing
headwords from 71 to 1). It sat open for roughly a day with auto-merge armed,
every check green and zero failures. Nothing surfaced it. The owner found it by
looking at the PR list.

The cause is that check marks answer "did CI pass on this head?" They do not
answer "does this branch still apply to main?" While #13815 was open, its base
moved by 106 commits, including other Hindi work that touched the same
chapters. Its `mergeable` field flipped to `CONFLICTING` and its
`mergeStateStatus` to `DIRTY`. A conflicted PR reports no failing checks, because
there is nothing to fail: CI already ran, on the old head, and passed. And
`gh pr merge --auto` is a conditional. In that state it simply does nothing, so
arming it reads as completion.

## Why the watcher missed it too

We had a watcher. It polled `mergeable` and treated only `CONFLICTING` as a
conflict. But GitHub computes mergeability lazily. For a window after every push
and every base change, the field reads `UNKNOWN`, not `CONFLICTING`. A poll that
lands in the window sees nothing wrong, and on a repository taking on the order
of a hundred commits a day to main that window reopens constantly. The lesson
(recorded in PR #13929) notes that running its own detection command while it
was being written returned two open PRs reading `UNKNOWN`. The failure mode
demonstrated itself.

The detection query is short:

```bash
gh pr list --state open --json number,mergeable,mergeStateStatus
```

`MERGEABLE` with `BLOCKED` is normal: checks are pending. `CONFLICTING` with
`DIRTY` is dead in the water. `UNKNOWN` is not reassurance, it means "ask again".

The rescue followed two rules that we now treat as standard. Generated artifacts
are regenerated, never hand-merged: every conflict in #13815 was in generated
output, and taking either side of a textual conflict gives a file that matches
neither input. And re-verify after resolving, because a clean textual merge can
still be wrong; the headline number was re-measured before the push.

## BLOCKED hides a failed check

A second watcher failure came about two weeks later, and it was found by the same
sort of accident. PR #15177 records it. A watcher polling `mergeStateStatus` and
printing only on change reported `BLOCKED` for a long stretch while two checks
were red. `BLOCKED` is what GitHub reports both while checks are running and after
they have failed, and the two states call for opposite responses. It was noticed only when
the watcher's own window expired and printed "check by hand".

That lesson's table is the part worth keeping. No single signal is sufficient:

| signal | blind to |
|---|---|
| `state` | DIRTY and BLOCKED, which both stay OPEN |
| `mergeStateStatus` | failed versus pending, both read BLOCKED |
| `gh pr checks` | merge conflicts, since a DIRTY PR can be all green |

The rule that comes out of it: when a watcher reports a steady value, ask what
that value would look like if the thing being watched had already failed. If the
answer is "the same", the watcher is decorative.

There is a related case we have not solved. A squash-merge can combine two PRs
that each passed CI into a main that fails. The lesson on file concerns a coverage
test added in one PR and a predicate extended in another. Neither was wrong
alone. That is a merge-queue problem, not a watcher problem, and a watcher cannot
solve it.

## The queue, not the compute

The second failure is about time. By the start of September builds were getting slower
and we measured instead of guessing. PR #13854 looked at 35 successful
pull-request runs of `ci.yml` and found:

| | |
|---|---|
| Mean wall clock per run | about 91 minutes |
| Execution summed across all 16 jobs | about 48 minutes |
| Median wait for `detect` to start | 43 minutes |
| `build` execution | 8.1 minutes median, 17 p90 |

The PR attributes about 70% of pull-request wall clock to queueing, not compute.
Be careful with the arithmetic: the 48 minutes is summed across jobs that run in
parallel, so it is not simply subtracted from 91. The 43-minute median wait for
the first job is the clearer figure.

The cause was structural. Eleven always-on conformance jobs declared no
`needs:`, so GitHub scheduled them ahead of `detect`, the job whose purpose is to
work out what a change needs. The planner was starved by the jobs it should have
been gating, and each run claimed 16 concurrent slots from a saturated ceiling,
lengthening the queue for every other run.

The fix was to let the build planner decide. A declarative registry,
`code/specs/data/ci-gates.json`, names each gated job with the packages it
exercises and the non-package paths it reads. The build tool evaluates it while
emitting the plan, and each job consumes its own `run_<gate>` flag as an `if:`.
Both clauses matter. Changes under `code/specs`, `code/grammars` and
`code/scripts` map to no packages, so a package-only gate would have skipped a
conformance job on a PR that only changed its manifest.

The PR also records what it did not do. It did not shard pull-request builds,
the obvious next lever, because build execution was only about 8 minutes and
sharding would multiply runner demand in the queue that was the bottleneck. And
the evaluation fails open by design: force mode, an unavailable git diff, or a
change to the workflow or registry runs everything, and main pushes always pass
`-force`, so a wrong gate on a PR is caught on merge.

We should not oversell the result. Our later measurement of median PR CI wall
clock over first-attempt successes, including queueing, goes from 5 minutes in
May to 53 in mid-October and 120 by late November (p90 184), while the BUILD file
count grew from about 1,000 to about 6,200. Skipping irrelevant jobs helped; it did
not outrun growth in packages, operating systems and runners. That capacity work
continues.

## Throughput, and what it does not mean

Over the 12 weeks starting 2026-09-07, 5,072 PRs merged into this repository.
Weekly counts were 630, 483, 294, 417, 532, 358, 393, 414, 246, 391, 380 and
534, and you can reproduce them with a GitHub search for merged PRs by week. That
is throughput. It is not value: a repository where agents split work into small
PRs will have a large PR count, and some of those PRs are lessons about earlier
PRs. Merged-PR count tells you the pipeline moves, and nothing about whether it
moves toward anything.

## What we took from it

- Treat check marks as an answer to one question only.
- Poll state you can interpret, and never read `UNKNOWN` or a steady `BLOCKED`
  as reassurance.
- End a session on a freshly read state table for every open PR, not on "N PRs are
  in flight".
- Measure the queue before optimising execution.
