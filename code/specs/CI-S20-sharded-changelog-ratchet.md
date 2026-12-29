# CI-S20: Sharded Changelogs Are Checked Everywhere

Issue: #22916. Related: HL22 (sharded documents), CLAUDE.md rule 12.

(CI-S18 and CI-S19 are taken by specs on unmerged branches.)

## Problem

Rule 12 asks every package to keep its changelog as one file per entry in
`CHANGELOG.d/`, with `_meta.md` as the entry point. The only check,
`check:doc-shards`, reads the documents listed in `DOC_SHARD_PLANS`: about 40
of about 500 `CHANGELOG.d` directories. The rest were never looked at. Some
have two shards with the same rank, some have no `_meta.md`, and some hold
bytes that are not UTF-8. Nothing stops a new package from starting with a
monolithic `CHANGELOG.md` either.

This spec adds one repository-wide check. It does not replace
`check:doc-shards`, which also proves byte-exact rebuild against a plan.

## Terms

- **Shard directory**: a directory named `CHANGELOG.d` anywhere under `code/`.
- **Shard**: a file directly inside a shard directory whose name ends in `.md`,
  `_meta.md` included. Other files (for example build journals) are not read.
- **Rank**: the five digits that start a shard name of the form
  `NNNNN-<anything>.md`. A shard without them has no rank.
- **Package directory**: any directory under `code/packages/` or
  `code/programs/` that holds a `CHANGELOG.md` (in any letter case) or a
  `CHANGELOG.d`.
- **Stale entry**: a baseline line that the tree no longer needs.

The check reads git's records (the index, or a commit), not the file system, so
a sparse checkout is checked in full.

## Rules

Only a **new** violation fails. Each baseline lists the violations that existed
when the check arrived, under `code/specs/data/changelog-shards/`.

### R1: every shard directory is well formed

No baseline. Each shard directory must:

1. hold `_meta.md`;
2. hold only regular files: no symbolic link, submodule, sub-directory or
   unresolved merge stage;
3. parse: every shard is valid UTF-8, holds no NUL byte and no merge-conflict
   marker line (`<<<<<<< ` or `>>>>>>> `);
4. use plain names: no control character (C0 or DEL) in any name, and the
   suffix of a Markdown shard is lowercase `.md`.

`_meta.md` is matched exactly, so `_META.md` alone is a missing `_meta.md`.

"Parse" deliberately stops there. Shard names and heading levels differ across
the repository; only the documents in `DOC_SHARD_PLANS` have a declared shape.

### R2: a repeated rank is a warning

**Owner decision on #24243** (option 1). Shards in one directory may share a
rank. R2 names the files that do, as a warning: it never changes the exit
status. It used to fail, which forced queued branches to re-rank again and
again, and two pull requests that each passed could still turn main red.

**Tie-break.** Shards are ordered by rank, then by the full file name compared
byte-wise. The rank is the fixed-width start of the name, so this is one plain
sort of the names, with no locale or case folding and no dependence on the
order a directory lists them in. A newest-first document reads that order
backwards, ties included. So the order of two tied entries is stable on every
machine, but says nothing about which was written first. Choosing a fresh rank
is a courtesy, not a requirement.

The order is implemented by `doc-shard.ts` (`listDocShardNames`,
`joinDocShards`) and by `journal_release.py` (`changelog_entries`); each has a
test with two shards at one rank.

`repeated-ranks-baseline.txt` is still read. A directory on it is not warned
about; that is all an entry does now.

### R3: no new monolithic changelogs

`monolithic-baseline.txt` lists the package directories that already had a
`CHANGELOG.md` and no `CHANGELOG.d`. A package directory in that state that is
not listed fails. `changelog.md` and other letter cases count as
`CHANGELOG.md`.

The Go scaffold generator creates new packages already sharded: `_meta.md`
plus one first shard.

### R4: no empty shards

`empty-shards-baseline.txt` lists the shard files that were already 0 bytes. An
empty shard that is not listed fails: its entry was never written.

### R5: baselines only shrink

With `--base-ref REF`, every baseline is compared with the file at the merge
base of `REF` and the commit being checked (`--rev`, or `HEAD` when checking
the index). Any line added since then fails, even when the tree
would satisfy it. A base without the file (the change that introduces the
check) is reported and skipped. A base ref that cannot be resolved is an error.

Follow-up: once this check is on main, a baseline missing at the merge base
should become an error instead of a note.

### Stale entries warn

A stale entry (a package now sharded, removed or moved; a directory that no
longer repeats a rank; a shard no longer empty) prints a warning naming the
file and the exact line to delete. It does **not** fail. A pull request that
was already open when the check arrived may shard a listed package, and
merging it must not turn main red. `prune` removes the stale lines.

A baseline file is one repository-relative path per line, sorted, without
duplicates; lines starting with `#` and blank lines are ignored.

## Running it

```bash
python3 code/scripts/changelog_shard_policy.py check [--base-ref origin/main] [--rev COMMIT]
python3 code/scripts/changelog_shard_policy.py prune   # delete stale lines
python3 code/scripts/changelog_shard_policy.py write   # regenerate the baselines
```

`check` reads the index, so `git add` new shards and baseline edits first. It
exits 0 when there is no new violation (warnings, R2 included, do not count), 1
on findings and 2 when it cannot tell. `prune` never adds a line. `write` lists
every directory that repeats a rank today; R5 still refuses lines added that
way. `prune` and `write` refuse to write through a symbolic link or outside the
repository, or to record a path holding a control character. Printed lines show
control characters as `\xNN`. CI runs `check` from
`code/scripts/portfolio_checks.d/changelog-shards.json` with
`--base-ref origin/main`.

## Structure

`code/scripts/changelog_shard_core.py` is pure: it receives a small `Repo`
port (list entries, read blobs, find the merge base) and returns findings and
warnings. `code/scripts/changelog_shard_policy.py` is the entry file and the
only one that runs git or writes files. The port is a hand-written bridge: no
generated Warrant capability interface exists for Python scripts yet.

## Known gaps, accepted for phase 1

- **Tie order is not authoring order.** Two entries at one rank render in file
  name order, whichever merged first. This is accepted (#24243). It also means
  append-only directories (`doc_shard_globs` in
  `.github/workflows/human-languages-books.yml`), where a shard cannot be
  renamed, never need a renumbering.
- **Unranked names.** A shard such as `0.1.0.md` cannot collide, so R2 does not
  see it, and nothing requires new shards to carry a rank.
- **Appends to a monolith.** R3 does not stop new entries in a baselined
  `CHANGELOG.md`, and does not report a `CHANGELOG.md` committed beside a
  `CHANGELOG.d`.
- A stale entry, until pruned, still allows its violation to come back.
- A shard deleted together with its history is not detected.
