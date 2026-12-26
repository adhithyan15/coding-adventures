# CI-S19 — The warehouse: keep working locally, open pull requests in FIFO order when CI has room

Status: adopted. This is the owner's working rule, decided 2026-12-26.
It is a way of working. It adds no CI check.
Related:
- the owner's CI rule, [LANG108 "Where checks run"](LANG108-iir-universal-target.md#where-checks-run);
- CLAUDE.md "Check lessons.d first", "Document mistakes" and "Changelogs required, and sharded", and its Workflow section;
- the lessons:
  - [a warehouse pass does not validate a smaller extracted PR](../../lessons.d/a-warehouse-pass-does-not-validate-a-smaller-extracted-pr.md);
  - [preservation pushes must respect the repository ref update limit](../../lessons.d/preservation-pushes-must-respect-the-repository-ref-update-limit.md).

## 1. Why

The repository runs on the free GitHub Actions plan. Many sessions share its runner concurrency, so
the queue of waiting workflow runs is routinely above 50. A pull request opened into that queue
waits hours for its checks.

An agent that stops to wait for CI wastes the one resource that is not scarce: local compute.

The owner's rule:

> Code is committed locally in a durable fashion. Pretty much anything you need to make a PR is
> committed locally and you can branch on top of it to keep working locally. Once CI catches up you
> go in FIFO order: start with the oldest commit or branch that everyone has branched off of, push
> it, and keep working locally. The only limit locally is disk space.

The owner added on 2026-12-26: "You can always push branches up to GitHub. You just don't have to open
PRs." A branch push starts no workflow (WH19). What costs CI is opening a pull request, and pushing to
a branch that has an open one.

CI contention is expected to last. This spec makes the rule precise, so that every agent works the
same way and any agent can pick up another's warehouse.

## 2. Terms

| Term | Meaning |
|---|---|
| **Warehouse** | The set of branches that are finished but have no pull request yet. They are committed locally and pushed to GitHub as plain branches (WH18). |
| **Shelf** | One branch in the warehouse. It holds everything its pull request needs (WH03), so opening its pull request is mechanical. |
| **Parent** | The shelf, or `origin/main`, that a shelf was branched from. A shelf whose parent is `origin/main` is a **root**. |
| **Manifest** | The ordered record of the warehouse (WH06). |
| **PR window** | A moment when the CI queue is below the threshold (WH08). |
| **Push** | A `git push` of a branch. Always allowed (WH18). It is not the same as opening a pull request. |

## 3. Rules

### 3.1 Never block on CI

| ID | Rule |
|---|---|
| WH01 | **CI never blocks work.** An agent with work to do keeps doing it locally, whatever the queue. A full queue changes only *when* a shelf's pull request is opened. It never changes *what* is worked on, and never means waiting idle. |
| WH02 | **Disk is the only local limit.** Run as many workers as disk allows (WH13). Do not hold back work to save CI minutes: CI cost falls on pull requests, not on local work or branch pushes. |

### 3.2 What a shelf holds

| ID | Rule |
|---|---|
| WH03 | **A shelf is complete.** It holds everything its pull request needs, committed: the spec first (CLAUDE.md "Specs first"), code, tests, a sharded `CHANGELOG.d` entry, README and BUILD changes, and any spec update the implementation forced. The repository's normal standards apply to a shelf exactly as to a pull request. A shelf is not a draft. |
| WH04 | **Committed, never loose.** Work in the warehouse is commits on named branches. It is never a stash (the stash stack is shared across worktrees and sessions), never uncommitted changes, and never state that exists only in a worktree directory or a scratch file. |
| WH05 | **Branches, not worktrees.** Once a shelf is committed and pushed to GitHub (WH18), remove its worktree with `git worktree remove` and `git worktree prune` only. A branch costs almost nothing on disk; a worktree with build output costs 1 to 20 GB. Never `git branch -d` a shelf before its pull request merges: `-d` succeeds whenever the checked-out branch is a child shelf. Never remove a worktree that another session is using or that is locked. |

### 3.3 The manifest

| ID | Rule |
|---|---|
| WH06 | **Keep a manifest.** For each shelf, record:<ul><li>branch name and head commit;</li><li>parent;</li><li>the issue it closes;</li><li>review status at that exact head (`PASS`, `FAIL` or `pending`);</li><li>whether its head is on GitHub, or `local-only`, or `superseded by <branch>` (WH21);</li><li>known conflicts with other shelves or with `main`.</li></ul>Keep it where a container loss cannot destroy it and where writing it costs no CI, for example a comment on the work's tracking issue, updated when the warehouse changes. Writing a comment starts no workflow (WH19 explains how to check that this is still true). Each session keeps one manifest comment that names its owner. Edit only your own. Taking over another session's warehouse needs a hand-off recorded in both manifests. The manifest is the FIFO order (WH09). |
| WH07 | **Record review results against heads.** A review result belongs to one commit. Any change to a shelf after its review, including a merge of `main`, needs at least a review of the difference before its pull request is opened (WH11). |

### 3.4 Opening pull requests

| ID | Rule |
|---|---|
| WH08 | **PR window.** Open a pull request, or push to a branch that has an open one, only when the number of queued workflow runs in the repository is below **50** (owner, 2026-12-26). Check it right before each one, not once per batch: `gh api "repos/adhithyan15/coding-adventures/actions/runs?status=queued&per_page=1" --jq .total_count`. Branch pushes without a pull request are not gated (WH18). |
| WH09 | **FIFO from the root.** In a PR window, open the pull request of the **oldest root shelf** first, meaning the oldest shelf whose parent is already on `main`. Shelves that others were branched from go first, because they unblock the most. A child shelf's pull request waits until its parent has *merged*, not merely been opened: the repository squash-merges, which rewrites the parent's commits, so a child opened before its parent merges carries the parent's diff. A red or stalled parent holds back only its own descendants; other roots proceed. If a parent is abandoned, re-parent its children onto `origin/main` (WH21), re-review them, and update the manifest. |
| WH10 | **One pull request at a time per window check.** After opening one, check the queue again (WH08) before the next. Opening a pull request adds runs to the queue. |
| WH11 | **Assemble, then verify, at the exact head.** Before opening a shelf's pull request:<ol><li>merge the current `origin/main` into it;</li><li>resolve conflicts;</li><li>re-pick its changelog shard ranks now (CLAUDE.md "Changelogs required, and sharded") and check them against every ref (`git for-each-ref`) for duplicates;</li><li>regenerate lock files if needed;</li><li>rerun the affected tests locally;</li><li>get a security review of that exact head;</li><li>push that head (a fast-forward), then open the pull request.</li></ol>Earlier green results on a larger or older branch do not carry over (lesson: a warehouse pass does not validate a smaller extracted PR). |
| WH12 | **Opening it:**<ul><li>open the pull request from the shelf's existing branch (ready for review, `Closes #n`);</li><li>turn on squash auto-merge;</li><li>watch it to green without blocking other work (WH01).</li></ul>A red check is fixed on that shelf's branch, and the fix is merged into its children. |

### 3.5 Branching and upkeep

| ID | Rule |
|---|---|
| WH13 | **Disk watermarks.** Measure free space with `df` on the disk that holds the checkout.<ul><li>Start new build work only above **20 GB**.</li><li>Below **15 GB**, start none.</li><li>Below **10 GB**, workers delete their build output (`target/`, `node_modules/`, and so on).</li></ul>Every worker keeps its own footprint small: it deletes build output between large builds and at the end, turns off debug info where the toolchain allows (for example `CARGO_PROFILE_DEV_DEBUG=0`), and uses a sparse checkout for work that touches only documents. |
| WH14 | **Fan out, don't chain.** Branch from `origin/main` unless the work truly needs an unmerged shelf. Every link in a chain adds a merge and a re-review when its pull request is opened, and long chains of overlapping text conflict at every step. Where a chain is needed, keep it short and record each parent in the manifest. |
| WH15 | **One worker per package.** Two concurrent shelves that edit the same package conflict when their pull requests are opened. Give each package to one worker at a time. Independent packages run in parallel. |
| WH16 | **Keep shelves fresh.** On a regular cadence (at least once a day, and whenever a parent merges), merge `origin/main` into each shelf, or at least test it with `git merge-tree --write-tree origin/main <shelf>`. That way conflicts are found while they are small. When a parent merges, first merge the parent's final head into each child (it may have gained fixes after the child branched), then `origin/main`; drop duplicated changelog shards and re-rank any that collide. |
| WH17 | **No CI shifting.** The warehouse is never a reason to add, remove, weaken or move a global CI check. Getting through the queue faster does not justify it. Whether a check runs on every pull request or locally plus a `main`-only reconciliation job is decided on its own, under the owner's CI rule (LANG108 "Where checks run"). Local runs before a pull request (WH11) are in addition to CI, not in place of it. |

### 3.6 Remote preservation

| ID | Rule |
|---|---|
| WH18 | **Push every shelf to GitHub as a branch, without a pull request.** The owner allows this at any time (2026-12-26), whatever the queue: a branch push starts no workflow (WH19), so it costs no CI. It makes the warehouse durable, because in an ephemeral cloud session an unpushed branch is lost when the container is reclaimed. Push the shelf under its own branch name, so its pull request later needs no new branch. Re-push after every change, including WH16 refresh merges. Never push a shelf as a tag: a tag matching a release pattern starts a release workflow. A shelf that cannot be pushed is marked `local-only` in the manifest, and keeps its branch like any other (WH05). A branch push lands nothing, so it needs no full review. Scan its diff for secrets and personal data before pushing, because the branch is readable on GitHub. The security review gates the pull request (WH11). |
| WH19 | **A preservation push is free only while the triggers say so.** On 2026-12-26 every `push:` trigger in `.github/workflows/` is limited to `main` or to tags, and no workflow uses `create`, `delete`, `issue_comment`, `issues`, `workflow_run` or `pull_request_target`. So a push to any other branch, or a manifest comment, starts no workflow. Re-check this before relying on it: list the workflows whose `on:` has a `push` without a `branches` or `tags` limit, or with `branches-ignore`, or any of those other events. A workflow added later can break the assumption. |
| WH20 | **At most two ref updates per push.** The repository's rules reject a push that updates more than two refs, and reject all of it. Push preservation refs one or two at a time, confirm each with `git ls-remote`, and never claim preservation from a push that was only started (lesson). |
| WH21 | **Fast-forward only; rewrites get a new name.** Never force-push a shelf: another session may have fetched it. A refresh is a merge, so it stays a fast-forward (WH16). When history must be rewritten (re-parenting under WH09, or replaying a branch as one commit), push the result under a new branch name with an `-rN` suffix, and mark the old branch `superseded by <new>` in the manifest. Delete the old branch only after the new one's pull request merges. |

## 4. The loop

1. **Work.** Take the next backlog item. Branch per WH14, build and test it, write its changelog and docs, and commit. Get it reviewed, push its branch with no pull request (WH18), record it in the manifest (WH06), and remove its worktree (WH05).
2. **Keep the workers busy.** When a worker finishes, start the next item, as far as WH13 allows. Never wait on CI (WH01).
3. **Open pull requests.** When the queue drops below the threshold (WH08), take the oldest root shelf (WH09):
   1. merge `main`, verify and review it (WH11), and push that head;
   2. open its pull request and turn on auto-merge (WH12);
   3. check the queue again before the next one (WH10).
4. **Merge.** When a pull request merges:
   1. merge the parent's final head, then `main`, into the shelf's children, and push them (WH16, WH18);
   2. delete the merged branch and its worktree;
   3. update the manifest.
5. **Repeat.**

## 5. Pitfalls seen on 2026-12-26

| Pitfall | Cause | Rule |
|---|---|---|
| Two shelves gave the same changelog rank to one package | Each picked a free rank when it was written, not when its pull request was opened | WH11, WH16 |
| Replaying an 11-commit spec branch onto `main` conflicted at almost every step | `main` had squash-merged an older copy of its parent | WH09, WH14. Replaying the branch's whole difference in one commit was far cheaper, under a new name (WH21). |
| A review passed on one head, but a later head went into the pull request | The review was not tied to a commit | WH07 |
| A shelf that dropped its own changelog sharding conflicted with the sharding pull request | Both edited the same changelog | WH14, WH16 |
| Waiting for the queue left workers idle for hours | CI was treated as a gate on work | WH01 |

## 6. Not yet automated

There is no tool for the warehouse yet. Two would help:
- a script that lists shelves in FIFO order, with each one's parent, its `merge-tree` status against `main`, and the queue depth;
- a check of WH19 that fails when a workflow would start on a non-`main` push.

Until they exist, the manifest is maintained by hand, and that is a recorded gap, not a pass.
