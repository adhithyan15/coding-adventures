# CI-S19: The warehouse pattern, or how to keep working while CI is saturated

## Status

Adopted 2026-12-26 at the owner's request. It is the standard way for every
agent and contributor to work when GitHub Actions is the bottleneck. It
formalizes a habit earlier agents had (the lessons at the end already say
"warehouse") but never wrote down. A first draft was numbered CI-S18; this
document replaces it, because S18 was also taken by the Mosaic capability gate
(PR #23708).

The procedure is followed by hand. No tool or CI check enforces it.

## Quick reference

| To | Do | Details |
|---|---|---|
| Push a warehouse branch | `wpush` (scans first) | [scan](#the-secret-scan), [push](#the-warehouse-push) |
| Check the gate | queued runs at or below the gate's number | [gate](#the-gate) |
| Review | `/security-review` plus the per-commit log; skip its push step | [review](#using-security-review-on-warehouse-work) |
| Release | `release <branch> <title> <body file>` | [release order](#release-order), [`release`](#worked-example) |
| Restack after a parent's squash | `restack <parent PR number>` | [restack](#after-the-parents-squash-merge) |

## Why

The repository is on GitHub Actions' free plan and the owner cannot pay for
more capacity yet, so contention is the normal state, not an incident. Every
pull request starts a large fan-out of jobs. An agent that finishes a change
and then waits for the queue produces nothing for hours.

In the owner's words:

> "The idea is that code is committed locally in a durable fashion. Pretty
> much anything you need to make a PR is committed locally and you can branch
> on top of it to keep working locally. Once CI catches up you can go in FIFO
> order for example. Start with the oldest commit/branch that everyone has
> branched off of and then push it and keep working locally. The only limit
> locally is disk space."

**CI is a delivery queue, not a work queue.** A busy queue, or CI refusing to
start jobs at all, is backpressure on delivery. It never stops work. A red
`main` or nightly is acceptable and is not a reason to stop either.

## Definitions

| Term | Meaning |
|---|---|
| **Warehouse branch** | A branch holding one PR's worth of work, with no open PR. Named `<readable-prefix>-<uuid>` (see "Branch names"), or a name the owner granted the session. |
| **Base** | The commit a warehouse branch was started from: a commit on `main`, or the head of another warehouse branch it depends on (its **parent**). |
| **Stack** | Warehouse branches linked parent to child. |
| **Ledger** | The record of the stack and its order. It is not a file: it is trailers in commit messages, read back with git. |
| **Warehouse push** | Pushing a warehouse branch. Costs no CI. |
| **Release** | Opening a PR for a warehouse branch, or pushing to a branch that has an open PR. Release is what spends CI, and what needs the full security review. |

## Why a PR-less branch is free

On `origin/main` at `bc26a17c76f` (2026-12-26) we parsed the `on:` key of all
60 files in [`.github/workflows/`](../../.github/workflows/):

| Event | Workflows | What it means for a branch without a PR |
|---|---|---|
| `push` | 45 | 40 are limited to `branches: [main]`; 5 to tags (`release-{bookmarks-extension,hello-world-extension,twig-vscode,venture,visicalc}.yml`). None matches another branch. |
| `pull_request` | 26 | Needs a PR. |
| `schedule` | 11 | Runs from the default branch. |
| `workflow_dispatch` | 51 | Manual. |
| `workflow_call` | 3 | `kiln-pilot.yml`, `kiln-sandbox.yml`, `neural-framework.yml`; run only when another workflow calls them. |
| `release` | 1 | `publish.yml`, when a release is published. |
| `create`, `delete`, `workflow_run`, `merge_group`, `pull_request_target`, `issue_comment` | 0 | Absent. |

So **pushing a branch that has no open PR runs zero CI.** Eleven such
`warehouse`-named branches on the remote showed zero runs the same day.

The limits of that statement:

- GitHub reads `push` triggers from the workflow file **in the pushed
  commit**. A warehouse branch that adds or widens a push trigger can run CI.
  Check any branch that touches `.github/workflows/`.
- Never push a tag from the warehouse; tags matching the five patterns above
  start releases.
- GitHub also runs workflows that are not files here (Dependabot, dependency
  graph, Pages). The Pages source branch could not be read from a cloud
  session. Do not use `gh-pages` or `dependabot/*` as a warehouse name.

## Commit discipline

Everything the PR needs is committed on the branch: code, tests, `CHANGELOG.d`
shards, README, specs, lessons. **Nothing lives only in a working tree or a
stash.** Delivery may happen in a different session with no memory of this one.

A branch records itself in the messages of its real commits. **No empty
commits:** under squash merge they add nothing but noise.

- The **first commit** carries `Warehouse-Branch` (this branch's full name) and
  `Warehouse-Parent` (the parent's full name `@<full sha>`, or
  `main@<full sha>`).
- The **finishing commit**, once reviewed, is the tip and carries the record,
  `Warehouse-Ready` and `Security-Review`. Write its subject and body as the PR
  title and description: they are what you pass to `release`.

All of these, and the attribution lines, go in **one final paragraph** with no
blank line inside it. Otherwise git does not treat them as trailers. A
one-commit branch looks like this:

```
feat(parser): parse arithmetic expressions

Adds precedence climbing over the lexer's tokens. Tested at 97% coverage.

Warehouse-Branch: warehouse/claude-parser-7c1e0b52-3d94-4a6f-9a1d-0f5b8e2c6a44
Warehouse-Parent: warehouse/claude-lexer-3f9c2d18-8b07-4e51-b6a3-91d4c7e05f2a@0123456789abcdef0123456789abcdef01234567
Warehouse-Ready: warehouse/claude-parser-7c1e0b52-3d94-4a6f-9a1d-0f5b8e2c6a44
Security-Review: passed at 89abcdef0123456789abcdef0123456789abcdef
Co-Authored-By: <the session's attribution line>
Claude-Session: <the session's link>
```

The id after `Security-Review: passed at` is the reviewed **tree**
(`git rev-parse HEAD^{tree}`), not a commit. Adding the record amends the
message, which changes the commit id and leaves the tree alone:

```bash
# after the review of HEAD has passed, and only if HEAD was never pushed
b=$(git branch --show-current)
git commit --amend --no-edit \
  --trailer "Warehouse-Ready: $b" \
  --trailer "Security-Review: passed at $(git rev-parse HEAD^{tree})"
```

`--trailer` adds to the existing last paragraph. Appending lines to a message
by hand easily starts a new one. To reword the title or description, run a
plain `git commit --amend` first and leave the last paragraph whole.

**Never amend a commit that has been pushed.** You push every checkpoint, so
plan for this: **the one commit that finishes the branch stays local while it is
reviewed**; then add the record and push. Make it small (the changelog shard and
documents suit it), because it is the only thing a reclaimed container can
take. If the review finds a security problem in that unpushed candidate, amend
the fix into it, so the problem is never published. If a tip is already pushed
when its review passes, carry the record on the next real commit; if there is
none, put the two record lines in the PR body file, which `release` also reads.

**Readiness is review status, not push status.** A pushed branch is unreviewed
until its tip carries the record and the tree matches. Any later commit, a
merge included, makes it *stale* until it is reviewed again and the record is
written into that newest commit (again, before it is pushed). Once a PR is
open, later review results go in the fix commit's message or a PR comment.

A branch is also not ready until the touched packages' BUILD steps, tests (with
coverage bars), linters and repository policy scripts pass **on this branch**
and CLAUDE.md's documents are updated. A branch held by the three-round review
limit gets no record.

### Using `/security-review` on warehouse work

The [`security-review` skill](../../.claude/skills/security-review/SKILL.md)
reads only the net diff, `git diff origin/main...HEAD`, and pushes as soon as
the review passes. For warehouse work:

- **Skip the skill's push step** until the record has been added to the
  finishing commit. Then push with `wpush` (below).
- Give the reviewer the per-commit log as well as the net diff:
  `git log -p --cc origin/main..HEAD`. It holds every commit the PR would carry,
  including every one not yet on origin.

**Why trailers and not a ledger file.** A shared file in the repository would
make every concurrent PR conflict (CLAUDE.md rule 9, and
[`lessons.d/_meta.md`](../../lessons.d/_meta.md) on why lessons are one file
each). A file kept only in the clone, such as under `.git/`, dies with the
container. Trailers travel with the branch when it is pushed.

## Durability: push always, scan first

Cloud sessions run in ephemeral containers; the disk is lost when the
container is reclaimed. **Durable means committed and pushed.** The owner,
2026-12-26:

> "You can always push branches up to Github. You just don't have to open PRs."

So a warehouse push is **always allowed and never waits for the CI queue**. Push
after every commit, work in progress included. The one exception is the
finishing commit while it is under review.

> **Before every warehouse push, scan every unpublished commit for secrets.
> The full `/security-review` is required before release, not before a
> warehouse push.**

The trade-off: the repository is public, so unreviewed code, including an
unfixed vulnerability in it, is visible before review, and a pushed commit
cannot be reliably withdrawn. Following the owner's direction means accepting
that in exchange for durability. It does not extend to secrets, which do harm
the moment they are published.

### The secret scan

**What a push publishes is history, not a diff.** A secret added in one commit
and removed in the next is still published. The scan reads each commit that no
branch on origin holds (for an existing branch, `origin/<branch>..HEAD` plus
anything merged in), merge resolutions included.

`scan` returns 0 **only when it looked and found nothing**, so always join it
to the push with `&&`, never with `;`.

```bash
scan() (   # 0 = clean, 1 = hit, 2 = could not look
  t=$(mktemp -d) || exit 2
  trap 'rm -rf "$t"' EXIT
  git fetch -q origin --prune || exit 2
  range="HEAD --not --remotes=origin"
  git -c core.quotePath=false log --diff-merges=cc --name-only --format= $range > "$t/names" || exit 2
  git log -p --cc --text --no-color --no-ext-diff --no-textconv $range > "$t/log" || exit 2
  # --cc hides a binary merge resolution behind "Binary files differ"
  git log --remerge-diff --text -p --no-color --no-ext-diff --no-textconv $range >> "$t/log" || exit 2
  hit=0
  look() {   # grep: 0 is a hit, 1 is clean, anything else is an error
    LC_ALL=C grep -a "$@"
    case $? in 0) hit=1 ;; 1) ;; *) exit 2 ;; esac
  }
  look -Ei '(^|/)(\.env(\..*)?|[^/]*\.env|\.netrc|id_(rsa|ed25519)|credentials(\.json)?|[^/]*\.(pem|key|p12|pfx))$' "$t/names"
  # added lines and commit messages only
  LC_ALL=C grep -aE '^([ +]?\+|    )' "$t/log" > "$t/added"; [ $? -le 1 ] || exit 2
  # token formats, case as issued, in content and in file names
  look -E 'A[KS]IA[0-9A-Z]{16}|gh[pousr]_[A-Za-z0-9]{20}|github_pat_[A-Za-z0-9_]{20}' "$t/added" "$t/names"
  look -E '(^|[^A-Za-z0-9_-])sk-[A-Za-z0-9_-]{20}|sk_live_[A-Za-z0-9]|AIza[0-9A-Za-z_-]{35}' "$t/added" "$t/names"
  look -E 'xox[abprs]-[A-Za-z0-9-]{10}|xapp-[A-Za-z0-9-]{10}|hooks\.slack\.com/services/' "$t/added" "$t/names"
  look -E 'PRIVATE[ ]KEY|://[^/ :@]*:[^/ @]+@|Bearer [A-Za-z0-9._-]{20,}' "$t/added" "$t/names"
  # suspicious names being assigned, any case
  q="[\"']"
  look -Ei "aws_secret_access_ke[y]|(password|passwd|secret|token|api_?key)$q?[[:space:]]*[:=][[:space:]]*$q?[A-Za-z0-9/+_.=-]{6,}" "$t/added"
  look -Ei "(secret|password|token|access_?key)[A-Za-z0-9_]*$q?[[:space:]]*[:=][[:space:]]*$q[^\"']{12,}$q" "$t/added"
  if command -v gitleaks >/dev/null; then
    gitleaks detect --redact --no-banner --log-opts="$range" || hit=1
  fi
  exit $hit
)
```

`gitleaks` is used as well when it is installed. The `grep` patterns always run,
because they are what has been tested against merge resolutions.

It is a coarse net: it does not see inside compressed or UTF-16 content and does
not know every credential format, so also know what you committed. Known false
positives include a variable named `token` assigned from `next_token()`, and
URL or key examples in documentation and tests. Read every hit. **If a hit is
or might be real, do not push.** Only when you have read every hit and each one
is a false positive may you run the `git push` line by itself.

On a real hit, rebuild the net result on a new, never-pushed branch from a
published base, remove the secret there, and scan again. A real credential is
also reported to the owner for rotation. (Once a parent's PR has merged and its
branch is deleted, the scan reads the parent's commits again; they are public
already.)

```bash
git switch --no-track -c <new branch> origin/<parent branch, or main>
git merge --squash <old branch>        # remove anything the net diff still holds
git commit                             # with this branch's trailers
```

### The warehouse push

A branch with an open PR is no longer a warehouse branch: a push to it is a
release. `wpush` scans, then refuses such a branch, immediately before pushing.

```bash
wpush() {   # warehouse push of the current branch
  r=repos/adhithyan15/coding-adventures
  b=$(git branch --show-current)
  if [ -z "$b" ] || [ "$b" = main ]; then echo "STOP: not on a work branch"; return 1; fi
  case $b in *[!A-Za-z0-9/._-]*) echo "STOP: branch name is not plain"; return 1 ;; esac
  scan || return 1
  open=$(gh api "$r/pulls?head=adhithyan15:$b&state=open" --jq '.[].number') ||
    { echo "STOP: could not ask whether $b has a PR"; return 1; }
  if [ -n "$open" ]; then echo "STOP: $b has open PR $open; this push is a release"; return 1; fi
  git push -u origin "HEAD:refs/heads/$b" || return 1
  if [ "$(git ls-remote origin "refs/heads/$b" | cut -f1)" = "$(git rev-parse HEAD)" ]
  then echo pushed
  else echo "NOT CONFIRMED"; return 1
  fi
}
```

**A released branch takes only reviewed pushes.** Work in progress continues on
a new branch, `<branch>-next-<uuid>`, made from it, which `wpush` accepts.
Reopening a closed PR counts as a release.

**If the push is rejected, the name is taken or the branch moved. Never force,
and never pull work that is not yours.** Push under a new name (a fresh
UUID), and put `Warehouse-Branch` (the new name) and `Warehouse-Parent` on the
unpushed tip.

A commit that adds or widens a workflow `push` trigger is the exception to
"push first": it can run on the push itself, so review it before pushing. Never
push a tag from the warehouse.

GitHub refused more than five new branches in one push on the first backup run
(2026-12-26), so push one branch at a time.

**A session restricted to named branches** holds one unit of work per granted
branch. It asks the owner for more branch names before stacking a second unit.
While that unit's PR is open, it has no `-next` branch: work in progress stays
local.

## Branch names

A new warehouse branch is named `<readable-prefix>-<uuid>`:

```bash
uuid() { uuidgen 2>/dev/null || python3 -c 'import uuid;print(uuid.uuid4())'; }
b=warehouse/claude-parser-$(uuid | tr 'A-F' 'a-f')
```

Two sessions working on the same topic then cannot pick the same name in any
practical sense. Use only letters,
digits, `/`, `.`, `_` and `-`: the recipes put names into URLs unescaped.
The prefix says what the branch is for, and it must still
match the patterns the session is allowed to push (`venture/`,
`claude/venture-`, and so on). A session restricted to one granted branch name
cannot choose names at all. Branches that already exist keep their names,
because PRs and stacked children refer to them.

A shell variable does not survive the session. Find a branch again by its
prefix:

```bash
git ls-remote --heads origin 'refs/heads/venture/html-parser-hardening-*'
```

## Stacking

Branch new work from what it actually depends on. With no dependency, branch
from `origin/main`: independent branches can be released in any order.

**Stack on the pushed parent head**, reviewed or not: branch from
`origin/<parent>`, never from a local branch that may be ahead or behind. A
child cannot be released until every commit it carries has been reviewed, which
release order guarantees for the parent's. The `ls-remote` check below costs
nothing and catches a reused or granted name.

```bash
git fetch origin --prune
parent=<the parent's full branch name, or main>
b=warehouse/claude-parser-$(python3 -c 'import uuid;print(uuid.uuid4())')
if ! found=$(git ls-remote --heads origin "refs/heads/$b"); then
  echo "STOP: could not ask origin about $b"
elif [ -n "$found" ]; then
  echo "STOP: $b exists on origin; choose another name"
else
  git switch --no-track -c "$b" "origin/$parent"
fi
# the first real commit's last paragraph then includes
#   Warehouse-Branch: $b
#   Warehouse-Parent: $parent@<git rev-parse origin/$parent>
```

A branch has **at most one parent**. If work needs two unreleased branches,
stack one on the other first (the second merges the first) and record that.

**When a parent changes, the child merges it. Never rebase, amend or
force-push anything already pushed.**

```bash
git fetch origin --prune
git merge origin/<parent's full branch name>
```

To test several independent branches together, merge them into a throwaway
local branch. Never commit a fix only there: fix the branch that owns the
code. A pass on the combination does not validate any one branch.

### Deriving the stack from git

Prefixes need not start with `warehouse/`, so look at every branch on
origin, and only at its commits that are not on `main`:

```bash
git fetch origin --prune
git for-each-ref --format='%(refname:strip=3)' refs/remotes/origin |
while read -r b; do
  [ "$b" = main ] || [ "$b" = HEAD ] && continue
  msgs=$(git log "origin/main..origin/$b" --grep="^Warehouse-Branch: $b\$" --format=%B)
  [ -n "$msgs" ] || continue
  parent=$(printf '%s\n' "$msgs" | sed -n 's/^Warehouse-Parent: //p' | head -1)
  tip=$(git log -1 --format=%B "origin/$b")
  since=$(git log "origin/main..origin/$b" --grep="^Warehouse-Ready: $b\$" --format=%ct | tail -1)
  if printf '%s\n' "$tip" | grep -qxF "Warehouse-Ready: $b" &&
     printf '%s\n' "$tip" | grep -qxF "Security-Review: passed at $(git rev-parse "origin/$b^{tree}")"
  then state=READY
  elif [ -n "$since" ]; then state=STALE
  else state=-
  fi
  printf '%s\t%s\t%s\t%s\n' "${since:--}" "$state" "$b" "${parent:--}"
done | sort -n
```

Each line is: when the branch first became ready (Unix time), its state now, its name, its
parent. The search is by the branch's own name because a child's history
contains its ancestors' trailers too. It is limited to `origin/main..` because
squash merges can copy trailers onto `main`.

A branch older than this spec has no trailers and is not listed. For one of
those, ask git which branches it contains:

```bash
ref=origin/<branch>
git for-each-ref --format='%(refname:short)' --merged="$ref" --no-merged=origin/main refs/remotes/origin
```

(Ancestry stops matching once a parent gains commits the child has not merged.
That is why the trailer is the record.)

## Release order

**Oldest base first.** Among `READY` branches whose parent is `main` or already
merged, release the one that others are stacked on; among equals, the earliest
ready time (FIFO). **A child opens its PR only after its parent's PR has
merged.** Before that, its PR would contain the parent's changes and pay CI
for them twice.

Ask whether a branch has, or had, a PR, and whether it merged (`merged_at` is
empty if it did not):

```bash
gh api "repos/adhithyan15/coding-adventures/pulls?head=adhithyan15:<branch>&state=all" \
  --jq '.[] | [.number, .state, .merged_at, .merge_commit_sha] | @tsv'
```

One PR per independently mergeable unit. Release from the warehouse branch
itself; do not copy it to another name.

### The squash commit message

The repository squashes with `COMMIT_MESSAGES`, so the commit on `main` is
built from the branch's commit messages, warehouse trailers included, and
editing the PR description does not change it. Outside cloud sessions,
`gh pr merge <n> --squash --auto --subject <title> --body-file <file>` sets it.
The cloud `ccr/auto_merge` route has no documented title or body parameter, so
**from a cloud session this is not controlled**: expect trailers on `main`, and
always search `origin/main..<ref>`.

### After the parent's squash merge

PRs merge by squash, so `main` receives one new commit `S` whose content is the
parent's but whose identity is new.

**Never merge `origin/main` into the child first.** If the parent's review
removed something after the child last merged it (a vulnerable file, say),
merging `main` alone keeps the child's old copy, silently, and the child's PR
adds it back. **First merge the parent's final head, then `main`.**

```bash
restack() {   # usage: restack <parent PR number>, on the child, tree clean
  r=repos/adhithyan15/coding-adventures
  local n info old merged S P
  n=$1
  if [ -z "$n" ]; then echo "usage: restack <parent PR number>"; return 1; fi
  [ -z "$(git status --porcelain)" ] || { echo "STOP: tree not clean"; return 1; }
  info=$(gh api "$r/pulls/$n" --jq '"\(.merged) \(.merge_commit_sha) \(.head.sha)"') || return 1
  read -r merged S P <<<"$info"
  # an unmerged PR also has a merge_commit_sha (GitHub's test merge): refuse it
  [ "$merged" = true ] || { echo "STOP: PR $n is not merged"; return 1; }
  git fetch origin main "refs/pull/$n/head" || return 1

  # the child's own change, before anything is merged
  old=$(git merge-base HEAD "$P") || return 1
  git diff --text "$old" HEAD > "$(git rev-parse --git-dir)/child-before.diff"
  git -c core.quotePath=false diff --no-renames --name-only "$old" HEAD \
    > "$(git rev-parse --git-dir)/child-files"

  git merge --no-edit "$P" || { echo "STOP: resolve, commit, then run the rest by hand"; return 1; }

  if [ "$(git merge-tree --write-tree "$S^" "$P" | head -1)" = "$(git rev-parse "$S^{tree}")" ] &&
     git merge-base --is-ancestor "$S" origin/main &&
     git merge-base --is-ancestor "$P" HEAD
  then
    # S is exactly S^ plus P, and HEAD already contains P
    git merge --no-edit "$S^" &&
    git merge --no-edit -s ours -m "Merge squash $S, already contained via $P" "$S" &&
    git merge --no-edit origin/main
  else
    echo "STOP: the squash differs from S^ + P; use the fallback below"
    return 1
  fi
}
```

If a merge inside it conflicts, resolve, commit and run the remaining lines by
hand. Do not run `restack` again: it would overwrite the saved diff. Why the
`-s ours` step exists: where the child edited lines the parent added, a plain
merge of `main` reports conflicts although nothing disagrees. `-s ours`
discards the other side, so it is correct **only** under the three tests shown.

**Fallback**, when the trees differ (the squash was not a plain application of
`P`): with `P` already merged, run `git merge origin/main`, and resolve each
conflict keeping `main`'s version of the parent's work plus the child's change.
Git keeps files the parent added even if the squash does not have them, so then
remove what the squash removed. A path the child edited, or that `main` has
again since the squash, is **kept** and reported: decide about each by hand.

```bash
n=<parent PR number>
r=repos/adhithyan15/coding-adventures
d=$(git rev-parse --git-dir)
read -r merged S P <<<"$(gh api "$r/pulls/$n" --jq '"\(.merged) \(.merge_commit_sha) \(.head.sha)"')"
if [ "$merged" != true ] || [ ! -f "$d/child-files" ]; then
  echo "STOP: the PR is not merged, or restack has not run here"
else
  git -c core.quotePath=false diff --no-renames --diff-filter=D --name-only "$P" "$S" |
  while IFS= read -r f; do
    if grep -qxF -- "$f" "$d/child-files"; then echo "KEPT, the child edited it: $f"
    elif git cat-file -e "origin/main:$f" 2>/dev/null; then echo "KEPT, main has it: $f"
    else git rm -q --ignore-unmatch -- "$f" && echo "removed: $f"
    fi
  done
  git diff --cached --quiet || git commit -m "Remove files the parent's squash removed"
fi
```

The comparison below is mandatory on this path too.

**Always finish by reading what the child now changes, against what it changed
before:**

```bash
git diff --text origin/main...HEAD > "$(git rev-parse --git-dir)/child-after.diff"
diff <(grep -v '^index \|^@@' "$(git rev-parse --git-dir)/child-before.diff") \
     <(grep -v '^index \|^@@' "$(git rev-parse --git-dir)/child-after.diff")
```

(`--text` makes changes to binary files show up, since the `index` lines that
would otherwise record them are dropped.) Every difference must be explained. A file that reappeared, or a change that
vanished, is a bug: plain git can drop a child's revert without a conflict
when `main` independently holds the parent's change. Then rerun the child's
tests and security review.

After any such merge, check for repeated `CHANGELOG.d` shard ranks against the
new base and pick ranks when you release (CLAUDE.md rule 12, which says
"after a rebase"; the warehouse merges instead).

## Spending CI

### The gate

**Release only while the repository's queued run count is at or below 75.**
The gate covers opening a PR and pushing to a branch with an open PR. Warehouse
pushes are never gated.

```bash
gh api 'repos/adhithyan15/coding-adventures/actions/runs?status=queued&per_page=1' --jq .total_count
```

The gate counts `status=queued` runs **only**. Runs in `pending` and other
states are not added (`pending` was 114 when `queued` was 62); the owner's
threshold has been applied to the queued count.

This section is the one place the number is written. When the owner changes it,
change it here. A newer instruction from the owner to your session wins over
the text; update the text.

- Check immediately before each release. Release at most two branches per open
  gate, re-checking in between: new runs take a while to appear in the count.
- While it is closed, schedule a later check (`send_later`, 30 to 60 minutes)
  and start the next piece of work in the same turn. **A gate check is never
  the only thing a session does.**

### Each push to a PR costs a full cycle

[`ci.yml`](../../.github/workflows/ci.yml) cancels a PR's in-progress run when
a new commit arrives (`cancel-in-progress` for every ref but `main`) and queues
a new one. Not every workflow cancels, so old runs can also pile up.

- **Batch.** A push carries everything known at that moment. Low and nit
  findings ride the next push that is happening anyway; they never cause one.
- Fixes you are not ready to spend CI on go to a side branch,
  `<branch>-next-<uuid>` (a warehouse push, free), and are merged in with the next
  release push, after review.
- **Never push only to change text.** Edit the PR body through the API, which
  starts no run:
  `gh api -X PATCH repos/adhithyan15/coding-adventures/pulls/<n> -f body="$(cat body.md)"`
- Do not open a PR, draft or not, whose parent has not merged. Drafts run CI
  too.
- Open ready PRs with squash auto-merge.

A push to an open PR is a release push. It happens only with the gate open and
the new commits reviewed (note the result in the commit message or a PR
comment), and it is still scanned:

```bash
scan && git push origin HEAD
```

## Disk is the only local limit

- Give each active line of work its own worktree and its own build output
  (`target/`, `node_modules`, `dist/`). Sharing a target directory between
  worktrees mixes their artifacts.
- Delete build output as soon as a verification has passed. It is regenerable
  and is most of the space.
- A branch waiting to be released needs no worktree. Before removing one,
  `git status --porcelain` must be empty and every commit must be on a remote
  branch (`git log HEAD --not --remotes=origin` prints nothing). A branch with
  an open PR is not waiting: keep its worktree.
- Remove worktrees of merged PRs, following
  [CLAUDE.md, "Clean up your worktree"](../../CLAUDE.md).
- Watch `df -h .` before large builds. Cloud sessions have a fixed writable
  allowance: "Avail 0" with low "Used" means it is spent. Deletes still work.

## Failure modes

| What happens | What to do |
|---|---|
| Push failed or unconfirmed | Compare `git ls-remote origin refs/heads/<branch>` with `git rev-parse HEAD`. Not equal means not durable: find out why before going on. |
| Push rejected (name taken, branch moved) | Never force or pull foreign work. Push under a new name with a fresh UUID. |
| Container reclaimed with unpushed commits | They are gone. Prevent it: push after every commit. A new session runs the derivation loop and carries on. |
| Parent changes after the child was reviewed | Child merges `origin/<parent>`, reruns affected checks, and reviews the delta, including any conflict resolution. |
| Two stacks conflict | The one released first wins. The other merges `origin/main` afterwards and resolves it, then re-verifies. Find it early with a throwaway combined branch. |
| CI is red on a parent | Fix it on the parent. Children get the fix by merging. Never patch the same bug separately in a child. |
| Parent is closed unmerged | The child cannot be released as is. Either it takes over the parent's commits as one unit, or the dependency is removed with a revert commit. |
| Stale warehouse branches | After the content is on `main`: `git push origin --delete <branch>`, **only** for branches you created. Merged PR branches are deleted by GitHub. |

## How this fits the other rules

- **CLAUDE.md, "create PRs as soon as a branch has meaningful work".** Under
  contention, "push early and often" means push *the warehouse branch*. The PR
  waits for the gate.
- **Feature branches, no commits to `main`, small commits, specs first:**
  unchanged.
- **`/security-review`:** before opening a PR and before every push to a PR
  branch, covering every commit the PR carries. A warehouse push needs only the
  secret scan. CLAUDE.md's Workflow section says the same. The three-round
  limit applies.
- **`/babysit-pr`:** after every release. It takes priority over new
  releases, not over new local work. Its fixes follow the batching rule.
- **Owner approval** is still needed for publishing, releases, making things
  public and anything irreversible.

## Worked example

Three stacked changes: a lexer, a parser that uses it, a CLI that uses the
parser.

```bash
export SCRATCH=$(mktemp -d)          # commit messages and PR text live here
git fetch origin --prune
uuid() { python3 -c 'import uuid;print(uuid.uuid4())'; }
lexer=warehouse/claude-lexer-$(uuid)
parser=warehouse/claude-parser-$(uuid)

# 1. lexer
git ls-remote --heads origin "refs/heads/$lexer"      # prints nothing
git worktree add --no-track -b "$lexer" .claude/worktrees/lexer origin/main
cd .claude/worktrees/lexer
# ... commit (first message carries Warehouse-Branch: $lexer and
#     Warehouse-Parent: main@<git rev-parse origin/main>) ...
wpush                                # scan && git push; no PR, so free
# ... implement, test; wpush after every commit ...
# ... keep the finishing commit local; /security-review; add the record ...
wpush

# 2. parser, on the pushed lexer head (same worktree is fine)
git fetch origin --prune
git switch --no-track -c "$parser" "origin/$lexer"
# first message: Warehouse-Branch: $parser
#   Warehouse-Parent: $lexer@<git rev-parse origin/$lexer>
# ... commit, wpush; before release: review, record ...

# 3. CLI, on the pushed parser head (reviewed or not): the same steps
```

In a new session, recover the names with
`git ls-remote --heads origin 'refs/heads/warehouse/claude-lexer-*'`.

Release order is lexer, parser, CLI.

`release` takes the PR title and a body file from you, so it works whatever the
tip is (a restacked child's tip is a merge commit). Trailers are used only to
check the record and the parent.

```bash
release() {   # usage: release <branch> <PR title> <PR body file>
  r=repos/adhithyan15/coding-adventures
  b=$1; title=$2; file=$3
  if [ -z "$b" ] || [ -z "$title" ] || [ ! -s "$file" ]; then
    echo "usage: release <branch> <PR title> <non-empty body file>"; return 1
  fi
  text=$(sed -E '/^(Co-Authored-By|Claude-Session|Warehouse-[A-Za-z]+|Security-Review):/d; /^[[:space:]]*$/d' "$file")
  if [ -z "$text" ]; then echo "STOP: the body holds only attribution and record lines"; return 1; fi

  queued=$(gh api "$r/actions/runs?status=queued&per_page=1" --jq .total_count) || return 1
  case $queued in ''|*[!0-9]*) echo "STOP: no queue count"; return 1 ;; esac
  if [ "$queued" -gt 75 ]; then echo "gate closed: $queued"; return 1; fi

  git fetch -q origin --prune || return 1
  case $b in *[!A-Za-z0-9/._-]*) echo "STOP: branch name is not plain"; return 1 ;; esac
  head=$(git rev-parse -q --verify "origin/$b^{commit}") || { echo "STOP: no origin/$b"; return 1; }

  # one release per head: no open PR, and no past PR of exactly this commit
  prs=$(gh api "$r/pulls?head=adhithyan15:$b&state=all" --jq '.[] | "\(.state) \(.head.sha)"') || return 1
  if printf '%s\n' "$prs" | grep -qE "^open |^closed $head\$"; then
    echo "STOP: $b has an open PR, or this head already had one"; return 1
  fi

  # the review record, in the tip message or the body file
  record=$(git log -1 --format=%B "$head"; cat "$file")
  if ! printf '%s\n' "$record" | grep -qxF "Warehouse-Ready: $b" ||
     ! printf '%s\n' "$record" | grep -qxF "Security-Review: passed at $(git rev-parse "$head^{tree}")"
  then echo "STOP: $b is not ready, or stale"; return 1; fi

  # a parent must be merged, and the child restacked onto its squash
  parent=$(git log "origin/main..$head" --grep="^Warehouse-Branch: $b\$" --format=%B |
    sed -n 's/^Warehouse-Parent: //p' | head -1)
  if [ -z "$parent" ]; then echo "STOP: $b records no Warehouse-Parent"; return 1; fi
  pb=${parent%@*}
  case $pb in *[!A-Za-z0-9/._-]*) echo "STOP: parent name is not plain"; return 1 ;; esac
  if [ "$pb" != main ]; then
    merged=$(gh api "$r/pulls?head=adhithyan15:$pb&state=all" \
      --jq '.[] | select(.merged_at) | "\(.number) \(.merge_commit_sha)"' | head -1)
    if [ -z "$merged" ]; then echo "STOP: parent $pb has no merged PR"; return 1; fi
    git fetch -q origin "refs/pull/${merged% *}/head" || return 1
    if ! git merge-base --is-ancestor "${parent#*@}" FETCH_HEAD; then
      echo "STOP: the merged PR of $pb does not hold the commit this branch was built on"; return 1
    fi
    if ! git merge-base --is-ancestor "${merged#* }" "$head"; then
      echo "STOP: restack onto the squash of $pb first"; return 1
    fi
  fi

  n=$(gh api "$r/pulls" -f head="$b" -f base=main -f title="$title" -F body=@"$file" --jq .number) || return 1
  if [ -z "$n" ]; then echo "STOP: no PR number"; return 1; fi
  # cloud sessions use this route; elsewhere: gh pr merge "$n" --squash --auto
  gh api -X PUT "$r/pulls/$n/ccr/auto_merge" -f merge_method=squash
}

git log -1 --format=%b "origin/$lexer" > "$SCRATCH/lexer.md"
release "$lexer" "feat(lexer): tokenize arithmetic" "$SCRATCH/lexer.md"
# then /babysit-pr, and go back to working on the parser or CLI
```

A branch may be released again after its PR merged or closed, once it has new
commits. After a merge, first `restack` it onto its own squashed PR.

When the lexer has merged, run `restack <lexer PR number>` on the parser, make
the before/after comparison, test, review, keep the merge commit
unpushed until it is reviewed, add the Ready record to it, `wpush`, and
`release` it (with its own title and body file) if the gate is open. Then run
`git merge "origin/$parser"` in the CLI. When the parser merges,
repeat for the CLI.

## Verification

An agent is following the pattern if every answer is yes:

```bash
git status --porcelain            # empty in every worktree
git stash list                    # nothing of yours
b=$(git branch --show-current)
git fetch origin --prune
if git rev-parse -q --verify "origin/$b" >/dev/null; then base="origin/$b"; else base=origin/main; fi
git log --oneline "$base"..HEAD   # empty, except a finishing commit under review
gh api "repos/adhithyan15/coding-adventures/actions/runs?branch=$b&per_page=1" --jq .total_count
                                  # 0 for a branch that never had a PR
```

- Does the derivation loop list each of your branches with a parent, and none
  you meant to release as `STALE`?
- Does every open PR of yours have a merged (or `main`) parent?
- Did every warehouse push follow a secret scan, and every release a full
  `/security-review`?
- Was the queued count at or below the gate at your last release?
- Did this session produce work, and not only gate checks?

## Lessons this builds on

- [`a-warehouse-pass-does-not-validate-a-smaller-extracted-pr`](../../lessons.d/a-warehouse-pass-does-not-validate-a-smaller-extracted-pr.md)
- [`keep-warehouse-only-fixture-prerequisites-separate-from-main-availability`](../../lessons.d/keep-warehouse-only-fixture-prerequisites-separate-from-main-availability.md)
- [`resolve-warehouse-references-and-paths-from-the-selected-revision-before-reading`](../../lessons.d/resolve-warehouse-references-and-paths-from-the-selected-revision-before-reading.md)
- [`restore-delivery-files-before-reading-them-in-a-new-worktree`](../../lessons.d/restore-delivery-files-before-reading-them-in-a-new-worktree.md)
