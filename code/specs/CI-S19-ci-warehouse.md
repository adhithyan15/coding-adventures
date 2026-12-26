# CI-S19: The CI warehouse (finish locally, release when CI has room)

## Status

Adopted as working practice. Nothing here is enforced by a gate; the helper and
the policy check in section 12 are **not implemented**. It applies to every
agent (Claude, Codex) and every person who pushes to this repository.

Where this spec and the "push early and often" bullet in `CLAUDE.md` disagree,
this spec wins while the release gate (section 5) is closed. Every other rule in
`CLAUDE.md`, including the security review before **any** push, still applies.

The owner has authorized pushing branches at any time, as long as no PR is
opened: "You can always push branches up to Github. You just don't have to open
PRs."

## 1. Problem and principle

The repository is on the free GitHub Actions plan and there is no budget to buy
more. The repository is public, so what runs out is not billed minutes but
**runner slots**: the plan runs only a small number of jobs at once (GitHub
documents 20, of which 5 may be macOS; check the current limits page before
relying on the figures). Everything else waits. With several agents pushing, the
queue has often held 50 to 120 workflow runs.

A push is therefore not free:

- every push to an open PR starts a new `ci.yml` run, plus every other
  workflow whose path filter matches. `ci.yml` selects its build jobs from the
  diff, but the run still queues for runners;
- `ci.yml` cancels superseded runs on non-main refs
  (`cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}`), so a second
  push throws away whatever the first run had finished.

Think of a bakery with one oven and several bakers. Crowding the oven door
bakes nothing sooner. The bakers shape loaves, set them on the rack, and load
the oven when there is a free shelf.

**Principle: local work is cheap and limited only by disk; CI capacity is the
scarce shared resource. Finish work fully on your machine, park it on `origin`,
and open its PR when CI has room.** Pushing a branch with no PR costs no CI
(section 3.3). Opening the PR is the only step the gate controls.

In this spec, to **release** an item is to open its PR.

## 2. The "ready" bar

An item MUST NOT enter the warehouse until everything needed to open its PR is
committed:

- code, tests, README, a sharded changelog entry and any spec updates;
- local tests pass, including a new test that was **shown failing** before the
  fix;
- an independent security review has passed;
- the PR title and body are written and stored as in section 3.2.

An item that reaches this bar SHOULD be parked on `origin` at once (3.3).
Releasing it should need no thought beyond merging main. Work that is not
ready yet is work in progress, not warehouse stock.

## 3. Durability

### 3.1 Branches and worktrees

Every item lives on its own local branch, checked out in its own worktree under
`.claude/worktrees/` (or `.codex/worktrees/`), or in a shared sparse warehouse
worktree that switches between branches. A shared worktree MUST be clean before
it switches, and only one agent may use it at a time.

**Committed work survives. Uncommitted work does not.**

### 3.2 PR metadata

A PR body in `/tmp` is lost with the machine. Store the title and body in git, as
a note on the item's **root commit**: the first commit that belongs to this item
and not to main or to its parent item. The first line of the note is the PR
title, the second is blank, the rest is the body.

```bash
PARENT=origin/main            # or the parent item's branch, for a stacked item
ROOT=$(git rev-list --first-parent --reverse "$PARENT"..HEAD | head -1)
git notes --ref=warehouse add -f -F body.md "$ROOT"
git notes --ref=warehouse show "$ROOT"                   # read it back
```

Merges never rewrite the root commit, so the note stays attached. This is one
reason stacks are never rebased (section 4).

To find an item's note later, without knowing where its parent was, walk its own
first-parent line and take the newest commit that has a note:

```bash
for c in $(git rev-list --first-parent origin/main..HEAD); do
  git notes --ref=warehouse show "$c" >/dev/null 2>&1 && { echo "$c"; break; }
done
```

This relies on every item having a note before anything is stacked on it, which
the ready bar guarantees.

**Second copy.** Notes are not fetched or pushed by default, so the body MUST
also be in the root commit's message, which travels with the branch. Draft the
body before making the first commit and use it as that commit's message (with
any attribution trailers):

```bash
git commit -F body.md
```

If the body changes later, update the note; the note is authoritative. Do not
rewrite history to update the message. Where the note cannot be pushed and the
change matters, add an empty metadata commit at the tip:

```bash
git commit --allow-empty -F body.md
```

That is unrelated to pushing an empty commit to restart CI, which section 8
forbids.

### 3.3 Remote parking (the default)

Cloud sessions run in containers that are reclaimed, so "local" is not durable
there. **Parking** a branch means pushing it to `origin` **without opening a
PR**. It is durable and costs no CI *if and only if* no workflow runs on that
push, which the audit below establishes.

A warehoused item SHOULD be parked as soon as it reaches the ready bar, and
re-parked after each new local commit. Parking does not wait for the gate.

#### The audit

Result for every file in `.github/workflows/` on `origin/main` at `e1d5d06360a`
(2026-12-26). "Branch push" means a push to a `claude/*` or `codex/*` branch.

| Workflow files | `push` filter | Fires on branch push? |
| --- | --- | --- |
| `ci.yml`, `build-kotlin.yml`, `build-ocaml.yml`, `build-ocaml-representative.yml` | `branches: [main]` | No |
| `deploy-*.yml` (all 24) | `branches: [main]` | No |
| `html-parser-upstream-audit.yml`, `human-languages-books.yml`, `journal-mosaic-web.yml`, `lang-runtime-safety.yml`, `lang-runtime-safety-deep.yml`, `matrix-rust-napi.yml`, `matrix-rust-python.yml`, `mosaicbook.yml`, `mycin-2026.yml`, `retire-language-ladder.yml`, `v8-test262.yml`, `visicalc.yml` | `branches: [main]` | No |
| `release-bookmarks-extension.yml`, `release-hello-world-extension.yml`, `release-twig-vscode.yml`, `release-venture.yml`, `release-visicalc.yml` | `tags:` only | No |
| `release-engram.yml`, `release-journal.yml`, `release-task-app.yml`, `kiln-declared-package.yml` | no `push` trigger | No |
| `build-swift.yml`, `codeql.yml`, `human-language-data-macos-full.yml`, `human-languages-books-macos.yml`, `kiln-census.yml`, `kiln-exechead-spike.yml`, `vos-capacity-full.yml` | no `push` (schedule and/or dispatch) | No |
| `kiln-pilot.yml`, `kiln-sandbox.yml` | `workflow_call` only | No |
| `neural-framework.yml` | `workflow_call`, `workflow_dispatch` | No |
| `publish.yml` | `release`, `workflow_dispatch` | No |

In total, 40 workflows restrict `push` to `main`, 5 push on tags only, and the
other 15 have no `push` trigger.

No workflow has a `create`, `delete`, `workflow_run` or unfiltered `push`
trigger. **None fires on a parked branch.** As live evidence, the 100 most
recent `push` runs were all on `main`, and parked branches that never had a PR
showed zero runs.

**Draft PRs are not free.** `ci.yml` runs on `pull_request: branches: [main]`
with the default activity types, which include drafts, and no job filters on
draft state. The same holds for the other `pull_request` workflows. Do not use
a draft PR as parking.

#### The audit is per tree, not only per main

For a `push` event GitHub reads the workflow files **from the commit being
pushed**. A parked branch that edits or adds a workflow, or that forked from an
old main, can therefore fire even though main is safe. Before parking, audit the
tree you are about to push:

```bash
python3 -I - HEAD <<'EOF'
import subprocess, sys
import yaml  # PyYAML
ref = sys.argv[1]
def git(*a):
    return subprocess.run(["git", *a], check=True, capture_output=True, text=True).stdout
quiet = {"pull_request", "pull_request_target", "schedule", "workflow_dispatch",
         "workflow_call", "release"}
bad = []
files = git("ls-tree", "--name-only", ref, ".github/workflows/").split()
for path in files:
    if not path.endswith((".yml", ".yaml")):
        continue
    doc = yaml.safe_load(git("show", f"{ref}:{path}"))
    on = doc.get("on", doc.get(True))  # YAML 1.1 reads a bare `on` as true
    if isinstance(on, str):
        on = [on]
    if isinstance(on, list):
        on = dict.fromkeys(on)
    for event, cfg in on.items():
        if event == "push":
            cfg = cfg or {}
            main_only = cfg.get("branches") == ["main"]
            tags_only = not ({"branches", "branches-ignore"} & set(cfg)) and (
                {"tags", "tags-ignore"} & set(cfg))
            if not (main_only or tags_only):
                bad.append(f"{path}: push")
        elif event not in quiet:
            bad.append(f"{path}: {event}")
if not files:
    bad.append("no workflow files found; wrong ref or directory")
print("\n".join(bad) or f"SAFE to park: {len(files)} workflow files checked")
sys.exit(1 if bad else 0)
EOF
```

The check is deliberately strict: an event it does not recognise is unsafe
until someone reads it. **If anything is listed, do not park** until that
trigger is narrowed.

#### Parking rules

- The security review MUST cover what you push. Parking is a push, and the
  repository is public: anything parked is published. When re-parking, have the
  new commits reviewed first. Do not park secrets, or a fix for a vulnerability
  that must stay private until merged.
- Park only branches you are allowed to push (for example `claude/*`,
  `codex/*`), and never `main`.
- The branch MUST NOT have an open PR. Once it has one, a push runs CI and
  section 8 applies.
- Never force-push a parked branch. Push no tags: some workflows fire on them.
- Push the branch, and the notes ref where your push permissions allow it:

  ```bash
  git push -u origin HEAD
  git push origin refs/notes/warehouse
  ```

  If another clone pushed notes first, the push is rejected. Merge, never force:

  ```bash
  git fetch origin refs/notes/warehouse:refs/notes/incoming
  git notes --ref=warehouse merge refs/notes/incoming
  ```

  If you may not push notes, the copy in the commit message (3.2) still travels
  with the branch.

### 3.4 Disk is the limit

- Check free space (`df -h .`) before each new worktree.
- Use sparse checkouts. A full checkout is several gigabytes.

  ```bash
  git worktree add --no-checkout -b claude/<item> .claude/worktrees/<item> origin/main
  cd .claude/worktrees/<item>
  git sparse-checkout set <dirs>
  git checkout
  ```

- Delete regenerable build output (for example `target-local/`) after testing.
- Remove worktrees after merge (section 9).

## 4. Stacking

When new work depends on warehoused work, branch from that branch and keep
going. Do not wait for CI. Parent and child are each parked on `origin`.

- Record the parent in the ledger.
- **Never rebase a stack.** Merge the parent (or main) into the child. Merges
  keep root commits, and so their notes, stable.
- When a parent gains commits, merge it into each child.

## 5. The release gate

The gate controls one thing: **opening a PR**. Parking is not gated. A PR may be
opened only when **all** of these hold.

> **Current owner setting: the repo-wide queued-run threshold is `50`.**
> Only the owner changes it, by editing this line. It is 50 because other work
> keeps the queue's floor at about that level.

1. **Repo-wide queue** below the threshold:

   ```bash
   gh api 'repos/adhithyan15/coding-adventures/actions/runs?status=queued&per_page=1' \
     --jq .total_count
   ```

2. **In-flight cap:** at most 6 of one agent's PRs waiting on CI. All agents
   may share one GitHub account, so count by your branch prefix or ledger:

   ```bash
   R=repos/adhithyan15/coding-adventures
   gh api --paginate "$R/pulls?state=open&per_page=100" --jq \
     '.[] | select(.head.ref | startswith("claude/<your-prefix>-")) | .head.sha' |
   while read -r sha; do
     gh api --paginate "$R/commits/$sha/check-runs?per_page=100" \
       --jq '.check_runs[].status' |
       awk '$0 != "completed" { w = 1 } END { exit !(w || NR == 0) }' && echo "$sha"
   done | wc -l
   ```

   A PR with no check runs yet counts as waiting.

3. **One release at a time:** open one PR, then re-measure.

**Backpressure.** CI refusing to start jobs counts as closed, even when the
queue number looks fine. The signs:

- a new push gets no check runs for a long time;
- checks stay `queued` and never move to `in_progress`;
- the queued count does not fall between checks.

When you see it, open no new PR and push nothing to open ones, keep working and
parking, and check again in about an hour.

**Cadence.** Re-check about every 30 minutes when the queue is within 5 of the
threshold, and about every 60 minutes otherwise. Do not poll faster.

## 6. Release order: FIFO by base

- Release the oldest **base** first: the root of the stack that the most other
  warehoused work is built on; ties go to the older root commit. A base's age is
  the date of its root commit (`git show -s --format=%cI <root>`).
- A child is released only after its parent has **merged** into main
  (section 7.1). Its PR targets `main`. `ci.yml` does not run for a PR whose
  base is another branch, so a PR stacked on GitHub would sit untested.
- Independent items go FIFO by root-commit age.
- The owner or a backlog manager may override the order for priority. The
  ledger records why.

Worked example. A was written first, B on top of A, C on top of B; D is
independent and older than B but younger than A.

```text
main ──●─────────────────────────────▶
        \
         A ── B ── C        stack rooted at A (two items built on it)
        \
         D                  independent, nothing built on it
```

Ship order:

1. **A**: the most-depended-on base, so it unblocks the most.
2. **D**: while A is in CI, B is not releasable yet, and D is ready.
3. **B**: once A has merged.
4. **C**: once B has merged.

If A merges before there is room for D, the order is by the same rules among
what is releasable: B is now the base with work built on it, so B goes before D.

## 7. Releasing an item

1. Re-check the gate (section 5).
2. Bring in main. Never rebase.

   ```bash
   git fetch origin main && git merge --no-edit origin/main
   ```

   For a child whose parent was squash-merged, do 7.1 first.
3. Resolve conflicts, and re-check changelog shard ranks (7.2).
4. Re-run the touched packages' tests. If the merge needed hand edits to code,
   get a fresh security review.
5. Scan commit messages and the PR body for closing keywords, so the PR does not
   close an issue by accident. No output means clean:

   ```bash
   ROOT=<root-sha>
   { git log --format=%B origin/main..HEAD; git notes --ref=warehouse show "$ROOT"; } |
     grep -iE '\b(close[sd]?|fix(e[sd])?|resolve[sd]?)\b:? *(([a-z0-9_.-]+/[a-z0-9_.-]+)?#[0-9]+|https://github\.com/[^ ]+/issues/[0-9]+)'
   ```

6. Bring the parked branch up to date while it still has no PR:
   `git push -u origin HEAD`.
7. Open the PR **ready for review**, with title and body from the note. These
   are REST calls, which also work in sessions where GraphQL (and so
   `gh pr create`) is blocked:

   ```bash
   git notes --ref=warehouse show "$ROOT" | sed '1,2d' |
     gh api repos/adhithyan15/coding-adventures/pulls \
       -f base=main -f head="$(git branch --show-current)" \
       -f title="$(git notes --ref=warehouse show "$ROOT" | head -1)" \
       -F body=@- --jq .number
   ```

8. Enable squash auto-merge: `gh pr merge <n> --auto --squash`, or in a cloud
   session:

   ```bash
   gh api -X PUT repos/adhithyan15/coding-adventures/pulls/<n>/ccr/auto_merge \
     -f merge_method=squash
   ```

9. Subscribe to or watch the PR (`/babysit-pr` where available).
10. Update the ledger.

Sessions without `gh` use their own GitHub tools for steps 7 to 9.

### 7.1 A child after its parent was squash-merged

A squash merge puts the parent's changes on main as one new commit that the
child's history does not know. If the child changed lines the parent had also
changed, a plain merge of main conflicts with the child's own base. Record the
squash commit as already merged, **after proving** it holds nothing new:

```bash
P=$(gh api repos/adhithyan15/coding-adventures/pulls/<parent-pr> --jq .head.sha)
S=$(gh api repos/adhithyan15/coding-adventures/pulls/<parent-pr> --jq .merge_commit_sha)
git fetch origin main
git merge --no-edit "$P"        # the parent's final head
git merge --no-edit "$S^"       # main just before the squash
[ "$(git merge-tree --write-tree "$S^" "$P")" = "$(git rev-parse "$S^{tree}")" ] &&
  git merge -s ours --no-edit "$S"
git merge --no-edit origin/main
```

`P` must be available locally: it is the parent's local branch, so keep that
branch until its children have merged it. If the `merge-tree` comparison fails,
do **not** use `-s ours`; merge main normally and resolve by hand. Afterwards
`git diff origin/main...HEAD` shows only the child's own changes.

### 7.2 Changelog shard ranks

Shards are ordered by a numeric rank in the filename. Two warehoused items do
not see each other, so both can pick the next number. Reserve ranks across the
whole warehouse: before choosing one, check main, open PRs and the ledger's
ranks in use, and record yours. Re-check at release time; main may have moved
past a reservation made days earlier.

## 8. Pushes to PRs that are already open

Every push to a branch with an open PR re-runs CI. (Branches without a PR are
parked, and are pushed freely under 3.3.)

- Merge main into an open PR only for a real conflict or a needed fix from main,
  never just to refresh it.
- Batch fixes into one push.
- Do not push again while CI for the previous push is still queued, unless that
  push is known to be broken.
- While the gate is closed you may still push fixes that turn a red PR green or
  repair main, and conflict resolutions. Batch these too.
- At most one re-run per failed job.
- Never push an empty commit, or close and reopen a PR, to kick CI.
- Never skip, disable or quarantine a test to get green.

## 9. After merge: cleanup

A squash merge leaves the branch looking unmerged to git, and GitHub usually
deletes the remote branch. So compare against what the PR actually merged. Do
not `git fetch` the branch.

```bash
git -C <path> status --porcelain                         # must print nothing
gh api repos/adhithyan15/coding-adventures/pulls/<n> --jq '.merged, .head.sha'
git -C <path> rev-parse HEAD                             # must equal head.sha
```

Only if the PR reports `true`, the status is empty and the two SHAs match, run
from the main checkout:

```bash
git worktree remove <path>     # no --force unless the only dirt is regenerable output
git worktree prune
git branch -D <branch>         # -D: a squash merge leaves it "unmerged"
```

If they differ, something is on your machine or on the PR that the other side
does not have. Find out what before deleting. Never remove a worktree that is
locked, has an open PR or is in use by another session.

A parked remote branch is released the same way, after its PR merges:
`git push origin --delete <branch>` if GitHub did not already delete it.

## 10. The ledger

Git itself is the source of truth for what is in the warehouse:

```bash
git branch --list 'claude/*' 'codex/*'          # local items
git notes --ref=warehouse list                  # <note-sha> <root-sha>
git ls-remote --heads origin 'claude/*' 'codex/*'   # parked, or has a PR
```

A human-readable table MAY be kept as a scratch file:

| Item | Branch | Parent | Root SHA | State | Shard ranks reserved | Notes |
| ---- | ------ | ------ | -------- | ----- | -------------------- | ----- |

It must be regenerable from git and is not shared repository state. **Do not add
a shared ledger file to the repository**: every concurrent PR would conflict on
it, which is what `CLAUDE.md`'s rule about shared status tables forbids. Backlog
status belongs in GitHub Issues.

## 11. Roles

- A **coordinator** (backlog manager) owns the gate, the order and the ledger.
- **Workers** implement items, run releases and clean up their worktrees.

One person or agent may hold both. Only one should decide releases at a time.

## 12. Future work (not implemented)

- `warehouse.py`: list items, compute the FIFO order and show the gate.
- A CI policy check that fails when a workflow gains a trigger that fires on a
  non-main push. Parking by default depends on that property, and it would
  otherwise end silently.
- Measure the queue by job count, not run count: one `ci.yml` run can hold many
  more jobs than a one-job workflow.

## 13. Verification

- **Parking is free:** run the audit in 3.3 against `origin/main` in place of
  `HEAD`; it must exit 0. Then, after parking a branch:

  ```bash
  gh api 'repos/adhithyan15/coding-adventures/actions/runs?branch=<branch>' --jq .total_count
  ```

  It must print `0`.
- **The gate:** the two commands in section 5 each print one number.
- **Metadata survives a merge:** on a warehoused branch, merge main and run
  `git notes --ref=warehouse show <root-sha>`; the body is unchanged.
