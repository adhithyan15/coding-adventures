# CI-S21: The warehouse pattern - keep working locally while CI is congested

## Status

The process below is in force for every agent and person working in this
repository. The queue gauge it uses is `code/scripts/ci_queue_gate.py`, tested
by `code/scripts/tests/test_ci_queue_gate.py`. The assumption that a branch
push costs no CI is enforced by `code/scripts/ci_push_triggers.py`, tested by
`code/scripts/tests/test_ci_push_triggers.py`. The ledger, the PR order and
the disk limits are **conventions**: no check enforces them. The "Known gaps"
section says what that leaves open.

## Why

This repository runs on GitHub Actions' free plan, and more runner capacity
cannot be bought for now. CI contention is therefore the normal condition, not
an incident. Work that waits for CI stops. Work pushed into a full queue makes
the queue longer for everyone, including for the branches it depends on.

So finished work is **warehoused**: committed, complete enough to become a
pull request at any moment, pushed to `origin` as a plain branch, and turned
into a pull request only when CI has room. New work is built on top of it
locally in the meantime. The only local limit is disk space.

The rule that outranks the rest: **CI never blocks local progress.**

## Definitions

A **warehoused branch** is a branch holding a complete, PR-ready commit set,
pushed to `origin` with no pull request yet. All of these are true of it:

1. The code, its tests, its spec, its `CHANGELOG.d` shard and its README are
   committed. Anything a PR would need is in the commits.
2. The BUILD of every affected package passed locally.
3. The security review that [CLAUDE.md](../../CLAUDE.md) requires before a push
   (`/security-review`) passed.
4. The review verdict is recorded against an **exact commit SHA**. A verdict on
   "the branch" is not a verdict: the branch can move after the review.

It is pushed as soon as its security review passes.

A branch missing any of these is **WIP**. WIP is committed locally. Until its
security review passes it is not pushed, and it is not in the PR queue.

The **gate** is the answer to "may I start CI now?". It is **open** or
**closed**.

**Backpressure** is CI refusing to start new jobs: runs sit in the queue while
almost nothing is in progress.

## Durability: the pushed branch is the record

Once reviewed, the branch on `origin` is the record. The working copy is not,
and a local commit alone is one lost disk or reclaimed cloud container away
from gone.

* Commit early. A WIP commit is cheap; a lost working tree is not.
* Never leave PR-ready work only in a working tree or a stash. Do not use a
  bare `git stash`: the stash is shared by all worktrees of a repository.
* **Push each warehoused branch to `origin`, with no PR, as soon as its
  security review passes**, following the push rules below. This does not wait
  for the gate.
* **Unreviewed WIP stays local**, protected only by local commits. CLAUDE.md
  requires `/security-review` before any push, and a branch-only push is still a
  push. So review soon: until then there is one copy.
* A worktree may be removed once `git status --porcelain` is empty and its
  head is on `origin`. `git worktree add <path> <branch>` recreates it.
* Never delete a warehoused branch, locally or on `origin`, before its PR has
  merged.

## Push rules

These apply to **every** push, including every branch-only push.

1. **The security review covers what is pushed.** In the branch's worktree, with
   `git status --porcelain` empty and `HEAD` the commit to be pushed, all of
   these must hold:
   * `git merge-base --is-ancestor <reviewed-sha> HEAD` succeeds;
   * `git log --no-merges <reviewed-sha>..HEAD --not origin/main` prints
     nothing. If it prints a commit, review again;
   * each merge listed by `git log --merges <reviewed-sha>..HEAD` has been read
     with `git show --remerge-diff <merge>`, which shows what the person
     resolving it changed. A resolution that changed the branch's own code, or
     added anything neither side had, means reviewing again.
2. **No workflow runs on the push.** `python3 code/scripts/ci_push_triggers.py`
   passes in that same worktree at that same commit. A branch that adds a
   `push`-triggered workflow would otherwise run it as soon as it is pushed,
   with the repository's secrets. A failure, or a check that could not run,
   means do not push. A sparse worktree needs `.github/workflows` and
   `code/scripts` checked out; a branch that predates the script merges
   `origin/main` first.
3. **One branch per `git push`.** The repository's ruleset refuses a push that
   updates more than 2 branches or tags (error `GH013`).

### Security fixes and early disclosure

This repository is public, so a pushed branch publishes its contents, including
a fix for a problem that is still present on `main`.

**Decision (coordinating agent, 2026-12-26):** nothing is released yet (owner:
"Nothing is released yet"), so pushing reviewed security fixes early is
accepted for now. **Once this repository publishes packages, security fixes
skip the early branch push** and go straight to a PR when the gate opens.

## What a push costs

| Push | Starts CI? | Waits for the gate? |
| --- | --- | --- |
| a branch with no open PR | no | no |
| a branch with an open PR | yes (`pull_request` runs again) | yes |
| opening a PR | yes | yes |

The first row holds only while no workflow runs on a branch push.
[`ci_push_triggers.py`](../scripts/ci_push_triggers.py) checks that in the
repository-wide contracts job. It reads every file in `.github/workflows/` and
fails on:

* a `push` trigger that matches any branch other than `main` (no `branches`
  filter, another branch or pattern, or `branches-ignore`); a `push` filtered
  only by `tags` or `tags-ignore`, each a non-empty string or list of strings,
  is allowed;
* a `create` trigger, which fires when a branch is first pushed;
* a trigger, branch or tag entry that is not a string, or a document with both
  an `"on"` key and a `true` key;
* a mapping that repeats a key, at any depth (YAML 1.1 `on` and `true` are the
  same key), because a loader that keeps only the last value would hide the
  first;
* a mapping key that is itself a list or mapping;
* a workflow over 1 MiB or with more than 16 aliases;
* a workflow it cannot read or parse, or finding no workflows at all.

Only reading and parsing are turned into findings. An error in the check's own
rules is left to end the run with a traceback and a non-zero status.

Changing this invariant means changing this spec first.

## Stacking

* New work that **depends** on a warehoused branch starts from that branch.
* New work that does not depend on one starts from `origin/main`. Unrelated
  work stacked on a warehoused branch waits for it for no reason.
* Record the **stack parent** of every branch in the ledger.
* When a parent changes (a review fix, a CI fix), merge the parent into each
  child. Do not rebase: a child and anything stacked on it share those commits.

## The ledger

Each agent keeps a ledger of its own warehoused branches **outside the
repository** (in its scratch directory). Do not commit a ledger: a shared,
mutable status table conflicts between concurrent PRs (CLAUDE.md rule 9).

One row per branch:

| Column | Meaning |
| --- | --- |
| branch | local branch name |
| head | SHA of the local branch head |
| pushed | SHA last pushed to `origin`, or `-` |
| reviewed | SHA the security review passed on, or `-` |
| parent | stack parent branch, or `origin/main` |
| state | `WIP`, `READY`, `PR` (open) or `MERGED` |
| class | PR class: `security`, `unblocker` or `normal` |
| notes | PR number, when it became ready, what it waits for |

For example (the values are invented):

```text
| branch          | head    | pushed  | reviewed | parent          | state | class  | notes        |
|-----------------|---------|---------|----------|-----------------|-------|--------|--------------|
| claude/parser-a | 1a2b3c4 | 1a2b3c4 | 1a2b3c4  | origin/main     | READY | normal | ready 09:10Z |
| claude/parser-b | 5d6e7f8 | -       | -        | claude/parser-a | WIP   | normal | needs review |
```

`READY` means warehoused, as defined above. A new commit on a `READY` branch
makes it `WIP` again until the review covers the new head.

The ledger can be lost. The branches cannot be rebuilt from the ledger, but the
ledger can be rebuilt from the branches (`git for-each-ref`, `git log`). A
branch whose review verdict is no longer known is `WIP` and is reviewed again.
An agent may also record the verdict on the commit itself with
`git notes --ref=security-review add`, which changes no SHA.

## The CI gate

Run the gauge before opening a PR or pushing to a branch that has one:

```bash
python3 code/scripts/ci_queue_gate.py          # one line
python3 code/scripts/ci_queue_gate.py --json   # for scripts
```

It only reads. Its exit code is `0` for open, `1` for closed and `2` when it
could not find out. **Not knowing means closed.**

* The gate is **open** when fewer than 50 runs are queued (`--max-queued`
  changes the limit) **and** there is no backpressure.
* A response that is not shaped like a run listing (a missing, negative or
  non-integer total, runs that are not a list, a run with a field of the wrong
  type) closes the gate.
* Runs queued for more than 24 hours are **ghosts**. They never drain, so they
  are not counted.
* **Backpressure** closes the gate even under the limit. The gauge reports it
  when at most `--idle-in-progress` runs are in progress and, in addition,
  either at least `--long-queue` runs are queued or the oldest live queued run
  has waited at least `--stall-minutes`. "No movement" between two checks (the
  same oldest run, the queue not shrinking) is also backpressure; the gauge is
  stateless, so compare two readings yourself.
* Under backpressure, **wait about an hour** before checking again, and keep
  working locally meanwhile.
* **At most 3 CI-starting pushes per gate check** (PRs opened, plus re-pushes
  to open PRs). Each adds runs, so check again before doing more. Backup pushes
  of branches with no PR do not count.

The owner set the limit of 50 and the one-hour wait. The backpressure numbers
(`--idle-in-progress 1`, `--long-queue 20`, `--stall-minutes 30`) were chosen
by the coordinating agents, not by the owner or by measurement, and can be
tuned.

## PR order

At the gate, first in, first out means **opening PRs**, **by stack**:

1. Open the PR for the base that others branched from first. Among independent
   stacks, the oldest goes first.
2. Security fixes may jump the queue. Next come unblockers: changes that other
   warehoused work, or `main`, is waiting on.
3. A child's PR is opened only after its parent's PR exists, and normally after
   that PR has merged. A child PR opened against `main` before then shows, and
   runs CI on, the parent's changes too.

## When the gate opens

For each branch, in order:

1. `git fetch origin && git merge --no-edit origin/main`. Merge; do not rebase
   a shared branch. If the parent PR was squash-merged, resolve the parent's
   content in favour of `main`, then check that
   `git diff origin/main...HEAD` shows only this branch's own changes.
2. Run the BUILD again on the merged result.
3. If the branch's own code changed since the reviewed commit (a fix, or a
   conflict resolution), run the security review again and record the new SHA.
4. Apply the [push rules](#push-rules) to the head being proposed.
5. Push that one branch, open a **ready** (not draft) PR, turn on auto-merge,
   and watch CI (`/babysit-pr`). Mark the ledger row `PR`, and `MERGED` when
   the expected head has merged.

CLAUDE.md says "push early and often" and to open a PR as soon as a branch has
meaningful work. Commit early and often, and push the branch once reviewed.
While the gate is closed, this spec decides *when* the PR is opened. A closed gate is never a reason to
skip the review or the BUILD.

## A queued run checks out a stale merge ref

A PR run that waits in the queue can check out the merge ref as it was when the
run was created, while the job fetches today's `origin/main`. A ratchet that
compares with the base can then fail on files the PR never touched, because
`main` changed them in the meantime. Fix: merge `origin/main` into the branch
and push **once**. Re-running the old run reuses the old ref. Confirm the cause
first (`git log --diff-filter=D origin/main -- <path>`).

## Disk is the only local limit

Check `df -h` before starting work.

* Make new worktrees sparse (`git worktree add --no-checkout`, then
  `git sparse-checkout set --cone <dirs>`, then `git checkout`).
* Under about **8 GB** free: no dependency installs.
* Under about **7.5 GB** free: stop workers.
* Reclaim space by removing clean worktrees of warehoused branches, and build
  output that can be regenerated.
* Never `git worktree remove --force` a worktree with uncommitted work.

## Must not

* Cancel or re-run other people's CI runs to make room.
* Push empty commits to kick CI.
* Weaken, skip or bypass a gate (tests, coverage, lint, review) to land faster.
* Let a closed gate stop local work.

## Known gaps

* **The free plan limits how many jobs run at once**, and one PR can start many
  jobs. The gauge counts workflow *runs*, not jobs, and does not know the
  plan's limit. 50 is an owner-chosen threshold, not a measured capacity.
* **Only `queued` runs are counted as waiting.** Runs that GitHub reports as
  `waiting` or `pending` (approvals, concurrency groups) are not. At most 1000
  queued runs are read; any beyond that count as live.
* **Backpressure detection is a heuristic** from one reading. A quiet queue with
  a slow-to-start runner can look like it.
* **Merge conflicts grow with warehouse age.** Merge `origin/main` into
  warehoused branches from time to time, while the conflicts are small, and
  review again if a resolution changed your code. Do not push to an open PR
  only to refresh it.
* **Ledgers are not shared between agents.** Two agents can warehouse work that
  conflicts or duplicates, and each sees only its own queue. The "3 pushes per
  check" limit is per agent, so several agents together can exceed it.
* **Unreviewed WIP has one copy.** It is lost with the disk or a reclaimed
  cloud container.
* **The push-trigger check reads this repository's workflow files only.** A
  webhook or third-party CI app could still react to a branch push.
* **The alias limit bounds merge expansion but does not remove it.** A large
  mapping merged repeatedly can still make the check slow and memory-hungry.
  A workflow file is read in full before its size is checked.
* **The push rules are not enforced by a hook.** An agent that skips them can
  still push a branch whose new workflow runs at once.
