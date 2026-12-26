# CI-S18: Sharded Changelogs Are Checked Everywhere

Issue: #22916. Related: HL22 (sharded documents), CLAUDE.md rule 12.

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
- **Shard**: a file directly inside a shard directory whose name ends in `.md`.
  Other files (for example build journals) are not read.
- **Rank**: the five digits that start a shard name of the form
  `NNNNN-<anything>.md`. A shard without them (and `_meta.md`) has no rank.
- **Package directory**: any directory under `code/packages/` or
  `code/programs/` that holds a `CHANGELOG.md` or a `CHANGELOG.d`.

The check reads git's records (the index, or a commit), not the file system, so
a sparse checkout is checked in full.

## Rules

### R1: every shard directory is well formed

No baseline. Each shard directory must:

1. hold `_meta.md`;
2. hold only regular files: no symbolic link, submodule, sub-directory or
   unresolved merge stage;
3. parse: every shard is valid UTF-8, holds no NUL byte and no merge-conflict
   marker line (`<<<<<<< ` or `>>>>>>> `).

"Parse" deliberately stops there. Shard names and heading levels differ across
the repository; only the documents in `DOC_SHARD_PLANS` have a declared shape.

### R2: ranks are unique within a shard directory

`code/specs/data/changelog-shards/repeated-ranks-baseline.txt` lists the shard
directories that already had a repeated rank when this check arrived. A
directory not on the list must not repeat a rank. A listed directory that no
longer repeats any rank is a **stale entry**, and fails until it is removed.

### R3: no new monolithic changelogs

`code/specs/data/changelog-shards/monolithic-baseline.txt` lists the package
directories that had a `CHANGELOG.md` and no `CHANGELOG.d` when this check
arrived. A package directory in that state that is not listed fails. A listed
directory that is no longer in that state (sharded, removed or moved) is stale,
and fails until it is removed.

### R4: baselines only shrink

With `--base-ref REF`, both baselines are compared with the files at the merge
base of `REF` and `HEAD`. Any line added since then fails, even when the tree
would satisfy it. A base without the file (the change that introduces the
check) is reported and skipped. A base ref that cannot be resolved is an error.

A baseline file is one repository-relative directory per line, sorted, without
duplicates; lines starting with `#` and blank lines are ignored.

## Running it

```bash
python3 code/scripts/changelog_shard_policy.py check [--base-ref origin/main] [--rev COMMIT]
python3 code/scripts/changelog_shard_policy.py write   # regenerate the baselines
```

`check` reads the index, so `git add` new shards and baseline edits first. It
exits 0 when clean, 1 on findings and 2 when it cannot tell. CI runs it from
`code/scripts/portfolio_checks.d/changelog-shards.json` with
`--base-ref origin/main`.

## Structure

`code/scripts/changelog_shard_core.py` is pure: it receives a small `Repo`
port (list entries, read blobs, find the merge base) and returns findings.
`code/scripts/changelog_shard_policy.py` is the entry file and the only one
that runs git or writes files. The port is a hand-written bridge: no generated
Warrant capability interface exists for Python scripts yet.

## Known gaps

- R2 is per directory: a listed directory may gain further repeats. Narrowing
  the baseline to individual ranks would close this.
- A shard with no rank cannot collide, so R2 does not see it.
- R3 does not stop appends to a baselined monolith, and does not report a
  `CHANGELOG.md` committed beside a `CHANGELOG.d`.
- Two pull requests that each add the same rank to one directory pass
  separately. The second to merge turns main red; renumber one shard.
- A shard deleted together with its history is not detected.
