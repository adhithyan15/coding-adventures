# CI-S18: The warehouse — keep working while CI is saturated

## Status

Adopted 2026-12-26 at the owner's request. It is the repository's standard way
for every agent and contributor to work when GitHub Actions is the bottleneck.
It formalizes a pattern earlier agents used under the same names ("warehouse",
"shelf"; see the lessons listed under "Lessons this builds on") but never wrote
down.

## Why

The repository runs on GitHub's free Actions plan. Runner minutes and
concurrency are limited, and every pull request starts a large fan-out of
jobs. The owner's rule is that **a branch is pushed for review only while the
repository-wide count of queued runs is under 50**:

```bash
gh api 'repos/adhithyan15/coding-adventures/actions/runs?status=queued&per_page=1' --jq .total_count
```

The queue often sits above that limit for hours. The failure this spec
prevents is an agent that finishes a change, finds the gate closed, and then
does nothing but re-check the gate. CI contention is expected to continue, so
waiting on it must never stop work. **CI is a delivery queue, not a work
queue.**

The idea, in the owner's words: code is committed locally in a durable
fashion. Everything needed to make a PR is committed locally, and you branch
on top of it to keep working. Once CI catches up, deliver in FIFO order,
starting with the oldest branch that everyone else built on, and keep working
locally. The only local limit is disk space.

## Terms

| Term | Meaning |
|---|---|
| **Shelf** | A local branch holding exactly one PR's worth of finished work, ready to push. "Finished" is defined in "What a shelf must hold". |
| **Base** | What a shelf was branched from: `origin/main`, or one or more other shelves it depends on. |
| **Warehouse** | A local integration branch: `origin/main` with every undelivered shelf merged in, oldest first. It is used to test the combined state and as a base for new work that needs several shelves. It is never itself a PR. |
| **Ledger** | The local record of shelves, in the order they were shelved, with each shelf's PR title and body. |
| **Gate** | The owner's push rule above: queued runs under 50, checked immediately before each push. |
| **Delivery** | Pushing one shelf, opening its PR with auto-merge on, and subscribing to its activity. |

## The loop

```
   work ──commit──▶ shelve ──▶ (keep working on top) ──▶ shelve ──▶ ...
                      │
                      ▼
               ledger (FIFO) ──gate open?──▶ deliver oldest eligible ──▶ PR, auto-merge
                      ▲                                                   │
                      └──────────── rebase dependents after merge ◀───────┘
```

1. **Work** on a branch. Commit often: no change is left uncommitted at the end
   of a turn. Work-in-progress commits are fine on a working branch.
2. **Shelve** when the branch meets "What a shelf must hold": record it in the
   ledger with its base, title and body.
3. **Keep working.** Branch the next piece of work from what it actually
   depends on:
   - **Nothing unshipped** → branch from `origin/main`. This is the default.
     It keeps PRs small and independent, so they can be delivered in any
     order.
   - **One shelf** → branch from that shelf.
   - **Several shelves** → branch from the warehouse, and record in the
     ledger the warehouse commit you branched from. At delivery,
     `git rebase --onto origin/main <that commit> <branch>` carries only the
     new commits.
4. **Check the gate on a timer, never in a loop.** Schedule the next check
   for 30-60 minutes out (`send_later`, a cron job, or a note to yourself),
   then go back to step 1. **A gate check is never the only thing a session
   does.**
5. **Deliver when the gate opens**, following "Delivery".
6. **After a delivered shelf merges**, rebase its dependents onto
   `origin/main` (see "Squash merges and stacked shelves"), remove the shelf
   from the ledger, and delete its worktree (CLAUDE.md "Clean up your
   worktree").

## What a shelf must hold

A shelf contains *everything* needed to open its PR, so that delivering it
later is mechanical and needs no memory of the session that made it:

- The commits, with messages that follow the repository's commit rules
  (attribution lines included).
- CHANGELOG.d shards for every package touched, plus the spec, README and
  lesson updates that CLAUDE.md requires.
- Local evidence that its checks pass *on the shelf alone*: the touched
  packages' BUILD steps, tests with their coverage bars, linters,
  `check_source_list.py`, and `monkey_patch_policy.py`.
- A passed `/security-review` of the shelf's diff against its base. Record
  the round count in the ledger. The three-round limit still applies; a shelf
  that hits it waits for the owner and is marked **held** in the ledger.
- The PR title and body, written out (the ledger holds the body file).

A shelf is not a scratchpad. Fixes found later go onto the shelf as new
commits. Re-run whatever the fix affects, and repeat the security review if
the fix changes code.

## The warehouse

The warehouse is **disposable**: the shelves are the truth. Rebuild it at any
time by starting from `origin/main` and merging each undelivered shelf in
ledger order. Merge conflicts between shelves are found here, early, instead
of in CI.

- Never commit a fix only on the warehouse. Fix the shelf that owns the code,
  then re-merge it or rebuild the warehouse.
- A merge commit's conflict resolution is the exception. Record it, then
  apply the same resolution on the later shelf when that shelf is delivered.
- **A green warehouse does not validate a shelf.** Each shelf is re-checked
  alone against current `origin/main` before delivery (lesson
  `a-warehouse-pass-does-not-validate-a-smaller-extracted-pr`).
- Name it `warehouse/<topic>`, and name shelves after their topic. Two agents
  sharing one clone must use distinct names.

## The ledger

The ledger is **local and never committed**. Mutable task status in shared
files is exactly what CLAUDE.md rule 9 forbids, because concurrent PRs
collide on it. It lives in the clone's common git directory, so every
worktree of the clone sees the same ledger:

```
$(git rev-parse --git-common-dir)/warehouse/ledger.jsonl   one JSON object per shelf, append-only
$(git rev-parse --git-common-dir)/warehouse/<shelf>.pr.md  the PR body for that shelf
```

Each ledger line records:
- `shelf`: the branch name;
- `head`: the full commit id when shelved;
- `base`: `origin/main`, the shelf branches it depends on, or a warehouse
  commit;
- `shelved_at`: the UTC time;
- `title`;
- `review_rounds`;
- `status`: `shelved`, `held`, `delivered #<n>` or `merged`.

A status change appends a new line; the last line for a shelf wins.

The git commit graph stays the authority on dependencies. The ledger is the
authority on order among independent shelves, and it holds the PR text.

## Delivery

When the gate is open:

1. **Choose** the oldest shelf in the ledger whose bases have all merged.
   This is FIFO with one constraint: a shelf whose parent has not merged
   cannot go first, because under squash merges its PR would carry the
   parent's changes as well. The oldest shelf that others built on therefore
   always goes first.
2. **Refresh** it: merge `origin/main` in (or rebase it, if it was never
   pushed). Check CHANGELOG.d for repeated ranks against the new base.
3. **Re-check it alone** on the refreshed base: the same checks that shelving
   required. If the refresh changed code beyond a clean merge, repeat the
   security review.
4. **Re-check the gate** immediately before pushing.
5. **Push** to the shelf's remote branch, open a ready (non-draft) PR with
   the stored title and body, enable squash auto-merge, and subscribe to its
   activity.
6. **Pace.** Deliver at most two shelves per gate opening, re-checking the
   gate before each. Every PR fans out into many jobs, and flooding the queue
   the moment it dips is how it got long.
7. Go back to work. Repairing CI failures on delivered PRs takes priority
   over new shelving, but it is still part of "working", not waiting.

## Squash merges and stacked shelves

Pull requests merge by squash, so a merged shelf's commits do not appear on
`main`. Its dependents still contain them. After the parent merges, move each
dependent:

```bash
git fetch origin main
git rebase --onto origin/main <parent shelf head as shelved> <dependent>
```

Use the parent's ledger `head` as the cut point, not the parent branch: by
then the branch may carry fix commits that `main` already has in squashed
form. If the rebase conflicts, resolve it the way the warehouse's merge
resolved it.

## Durability

"Committed locally" is durable only as long as the disk under it. This
repository is worked on from ephemeral cloud containers, which are reclaimed
when idle. So:

- **On a long-lived machine**, local commits are enough. Optionally, write
  `git bundle create <file> --branches='shelf/*' --branches='warehouse/*'`
  somewhere outside the clone.
- **In an ephemeral container**, push each shelf and the warehouse to a
  backup ref under `warehouse/` on `origin` as soon as it is shelved, and
  again after each change. A backup push is not a delivery: it opens no PR.

A backup push is free because **no workflow runs on a push to any branch
other than `main`**. This was checked on 2026-12-26: none of the 60 workflow
files has a `push` trigger that matches another branch, and the existing
`warehouse/*` branches on the remote show zero runs. Every PR still runs CI
through `pull_request`.

This is a property the repository must keep. A workflow change that adds a
push trigger on other branches would make every backup push expensive. The
first follow-up below adds a check that fails such a change.

Observed on the first backup run (2026-12-26):

- Seven new backup branches pushed one at a time each started **zero**
  workflow runs.
- **One push may create at most five branches.** A single `git push` of seven
  new refs had its first five accepted and the last two refused with "push
  declined due to repository rule violations". The repository's only
  ruleset (`BlockMainPush`) applies to the default branch alone, so the
  limit is GitHub's, not this repository's. Push backups one ref at a time.
- Because that ruleset covers `main` only, a backup ref can be force-updated
  after a shelf is rebased.

Name backup refs `warehouse/<agent>-<shelf>`. Delete a backup ref once its
shelf has merged; the merged PR is then the durable copy.

Backup refs follow the owner's branch rules for the session. A session
restricted to named branches asks the owner before pushing elsewhere.

## Disk

Disk is the only local limit, and on cloud containers it is a fixed
allowance (see the session's environment notes: a 0 "Avail" with low "Used"
means the allowance is spent).

- One worktree per active line of work, not one per shelf. A shelf needs a
  worktree only while it is being changed or re-checked.
- Remove a worktree as soon as its shelf is merged, following CLAUDE.md's
  cleanup steps. Delete build output (`node_modules`, `target/`, `dist/`) in
  worktrees whose shelves are waiting. It is regenerable, and it is most of
  the space.
- Before a large build, check the remaining allowance. If space runs out,
  clean regenerable output first. Deletes still succeed when writes fail.

## What this does not change

- The gate itself: queued runs under 50, set by the owner.
- Review rules: `/security-review` before every push, a three-round limit,
  and owner decisions on held shelves.
- What needs the owner's approval: publishing packages, releases, making
  repositories public, and anything irreversible.
- PR hygiene: ready for review, auto-merge on, `/babysit-pr` until green.

## Follow-ups

1. **Workflow trigger guard.** A test under `code/scripts/` fails if any
   workflow gains a `push` trigger that matches a branch other than `main`,
   so backup pushes stay free.
2. **`code/scripts/warehouse.py`**, a small tool with these commands:
   - `gate`: print the queued-run count, and exit 0 only when it is under 50;
   - `shelve <branch> --title ... --body-file ...`: append a ledger line;
   - `status`: list shelves in FIFO order, with eligibility;
   - `next`: print the oldest eligible shelf;
   - `rebuild`: recreate the warehouse from `origin/main` and the ledger;
   - `restack <merged-shelf>`: run the `--onto` rebase for its dependents.

   It reads git and the ledger, and pushes nothing itself: delivery stays a
   deliberate step, after a fresh gate check.

## Lessons this builds on

- `a-warehouse-pass-does-not-validate-a-smaller-extracted-pr`
- `keep-warehouse-only-fixture-prerequisites-separate-from-main-availability`
- `resolve-warehouse-references-and-paths-from-the-selected-revision-before-reading`
- `use-discovered-specification-paths-verbatim-when-reading-reviewed-shelves`
- `run-full-new-file-whitespace-checks-when-extracting-previously-reviewed-code`
- `restore-delivery-files-before-reading-them-in-a-new-worktree`
