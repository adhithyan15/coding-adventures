# CI-S21: The warehouse pattern - keep working locally while CI is congested

## Status

The process below is in force for every agent and person working in this
repository. The queue gauge it uses is `code/scripts/ci_queue_gate.py`, tested
by `code/scripts/tests/test_ci_queue_gate.py`. The ledger, the push order and
the disk limits are **conventions**: no check enforces them. The "Known gaps"
section says what that leaves open.

## Why

This repository runs on GitHub Actions' free plan, and more runner capacity
cannot be bought for now. CI contention is therefore the normal condition, not
an incident. Work that waits for CI stops. Work pushed into a full queue makes
the queue longer for everyone, including for the branches it depends on.

So finished work is **warehoused**: committed locally, complete enough to
become a pull request at any moment, and pushed when CI has room. New work is
built on top of it in the meantime. The only local limit is disk space.

The rule that outranks the rest: **CI never blocks local progress.**

## Definitions

A **warehoused branch** is a local branch holding a complete, PR-ready commit
set. All of these are true of it:

1. The code, its tests, its spec, its `CHANGELOG.d` shard and its README are
   committed. Anything a PR would need is in the commits.
2. The BUILD of every affected package passed locally.
3. The security review that [CLAUDE.md](../../CLAUDE.md) requires before a push
   (`/security-review`) passed.
4. The review verdict is recorded against an **exact commit SHA**. A verdict on
   "the branch" is not a verdict: the branch can move after the review.

A branch missing any of these is **WIP**. WIP is committed too (see below), but
it is not in the push queue.

The **gate** is the answer to "may I push now?". It is **open** or **closed**.

**Backpressure** is CI refusing to start new jobs: runs sit in the queue while
almost nothing is in progress.

## Durability: the commits are the record

The branch and its commits are the record. The working copy is not.

* Commit early. A WIP commit is cheap; a lost working tree is not.
* Never leave PR-ready work only in a working tree or a stash. Do not use a
  bare `git stash`: the stash is shared by all worktrees of a repository.
* A worktree of a warehoused branch may be removed once `git status --porcelain`
  is empty. Keep the branch. `git worktree add <path> <branch>` recreates the
  working copy later.
* Never delete a warehoused branch before its PR has merged.

This is a deliberate, narrow exception to the CLAUDE.md worktree clean-up rule,
which expects every commit to be on a remote branch before a worktree is
removed. That rule is about finishing a PR and deleting the branch. Here the
branch stays, so removing its clean worktree loses nothing committed. Untracked
files that are ignored by git are lost with the worktree, so nothing a PR needs
may live only in an ignored file.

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
| head | SHA of the branch head |
| reviewed | SHA the security review passed on, or `-` |
| parent | stack parent branch, or `origin/main` |
| state | `WIP`, `READY`, `PUSHED` or `MERGED` |
| class | push class: `security`, `unblocker` or `normal` |
| notes | PR number, when it became ready, what it waits for |

For example (the values are invented):

```text
| branch           | head    | reviewed | parent        | state | class     | notes               |
|------------------|---------|----------|---------------|-------|-----------|---------------------|
| claude/parser-a  | 1a2b3c4 | 1a2b3c4  | origin/main   | READY | normal    | ready 09:10Z        |
| claude/parser-b  | 5d6e7f8 | -        | claude/parser-a | WIP | normal    | needs review        |
```

`READY` means warehoused, as defined above. A new commit on a `READY` branch
makes it `WIP` again until the review covers the new head.

The ledger can be lost. The branches cannot be rebuilt from the ledger, but the
ledger can be rebuilt from the branches (`git for-each-ref`, `git log`). A
branch whose review verdict is no longer known is `WIP` and is reviewed again.
An agent may also record the verdict on the commit itself with
`git notes --ref=security-review add`, which changes no SHA.

## The CI gate

Run the gauge before pushing:

```bash
python3 code/scripts/ci_queue_gate.py          # one line
python3 code/scripts/ci_queue_gate.py --json   # for scripts
```

It only reads. Its exit code is `0` for open, `1` for closed and `2` when it
could not find out. **Not knowing means closed.**

* The gate is **open** when fewer than 50 runs are queued (`--max-queued`
  changes the limit) **and** there is no backpressure.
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
* **At most 3 pushes per gate check.** Each push adds runs, so check again
  before pushing more. A re-push to an open PR counts.

## Push order

First in, first out, **by stack**:

1. Push the base that others branched from first. Among independent stacks, the
   oldest goes first.
2. Security fixes may jump the queue. Next come unblockers: changes that other
   warehoused work, or `main`, is waiting on.
3. A child is pushed only after its parent's PR exists, and normally after that
   PR has merged. A child PR opened against `main` before then shows, and runs
   CI on, the parent's changes too.

## At push time

For each branch, in order:

1. `git fetch origin && git merge --no-edit origin/main`. Merge; do not rebase
   a shared branch. If the parent PR was squash-merged, resolve the parent's
   content in favour of `main`, then check that
   `git diff origin/main...HEAD` shows only this branch's own changes.
2. Run the BUILD again on the merged result.
3. If the branch's own code changed since the reviewed commit (a fix, or a
   conflict resolution), run the security review again on that delta and record
   the new SHA. A clean merge of `main` alone changes none of your code.
4. Verify that the head being pushed contains the reviewed commit:
   `git merge-base --is-ancestor <reviewed-sha> HEAD`.
5. Push, open a **ready** (not draft) PR, turn on auto-merge, and watch CI
   (`/babysit-pr`). Mark the ledger row `PUSHED`, and `MERGED` when the
   expected head has merged.

CLAUDE.md says "push early and often" and to open a PR as soon as a branch has
meaningful work. While the gate is closed, this spec decides *when* that
happens: commit early and often, push when the gate opens. A closed gate is
never a reason to skip the review or the BUILD.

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
  review again if a resolution changed your code. Do this locally; do not push
  only to refresh.
* **Ledgers are not shared between agents.** Two agents can warehouse work that
  conflicts or duplicates, and each sees only its own queue. The "3 pushes per
  check" limit is per agent, so several agents together can exceed it.
* **Local is not the same as backed up.** A commit survives a removed worktree,
  not a lost disk or a reclaimed cloud container. Until a branch is pushed,
  this pattern has one copy of it. Keep the queue moving when the gate is open.
