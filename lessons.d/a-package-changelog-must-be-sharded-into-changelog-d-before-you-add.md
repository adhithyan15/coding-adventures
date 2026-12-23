---
category: Repo policy / workflow reminders
---

# A package changelog must be sharded into CHANGELOG.d before you add an entry, or every concurrent PR collides on it

### What went wrong

Four Chief of Staff fixes were prepared in parallel worktrees (#12137, #22137,
#22136 and #22146). Three of them touched
`chief-of-staff-service-reconciler`, whose changelog was still one
`CHANGELOG.md`, and each added a bullet under `## Unreleased`. Once #12137
merged, rebasing the others onto it conflicted in that file every time. The
fixes did not overlap at all. The only shared line was "the next bullet goes
here".

One resolution was also wrong in a way that git did not report. The rebase put
the #22137 entry under the already-released `## 0.1.0` heading, because the
branch had been cut before an `## Unreleased` section existed. Nothing failed.
It was caught only by reading the file.

This is the same failure the repo already removed from `lessons.md` and from
the human-language books: a single append point serializes otherwise
independent work, and every "keep both" resolution blocks auto-merge and costs
a CI cycle.

### What to do

- **Before adding an entry to a package that still has a monolithic
  `CHANGELOG.md`, shard it first.** Do it in its own commit, or in its own PR
  when several in-flight branches touch the package. Use the repository tool,
  not a hand split, so the round trip stays byte-exact:
  `node dist/doc-shard-cli.js --shard` in
  `code/packages/typescript/human-language-data`, which is
  `npm run shard:docs`. Then run `npm run check:doc-shards`. The tool writes
  `CHANGELOG.d/_meta.md` as the entry point and one
  `NNNNN-SLUG-HEX8.md` shard per entry.
- **Each change then adds one new shard file.** Two branches adding two shards
  never conflict. Follow the existing shard lessons for the filename (rank,
  uppercase slug, eight-hex digest of the exact heading) and the heading level.
- **Pick the rank at push time, not at prep time.** After a rebase, list the
  directory for repeated ranks
  (`ls CHANGELOG.d | cut -c1-5 | sort | uniq -d` must print nothing). See
  "Changelog shard ranks chosen on a prep branch can collide with a PR that
  merges first".
- **New packages start sharded.** Do not create a fresh monolithic
  `CHANGELOG.md`.

The same reasoning applies to any file that every change appends to, such as a
spec's rule list or a README table. Before preparing parallel branches, check
whether they all append to the same file. If they do, shard it first, or
sequence the branches.

**Parallel PRs.** A rank check against `origin/main` does not see shards that
other open PRs add. #22529 and #22536 both added daemon rank `00430` while
open at the same time. When several PRs touch the same package, list the
shards each open PR adds (`git diff --name-only --diff-filter=A
origin/main...<branch> -- '*/CHANGELOG.d/*'`) and pick ranks that none of
them use.

