---
category: Repo policy / workflow reminders
---

# Sharding a package CHANGELOG.md never touches human-language-data's doc-shard-cli list or plan table

### What went wrong

Twice in one day (2026-12-26), a worker that had to shard a package's
monolithic `CHANGELOG.md` (CLAUDE.md rule 12) added the package's path to the
list inside `code/packages/typescript/human-language-data/src/doc-shard-cli.ts`,
so that the tool would accept it. A one-line documentation change in one
package then also edited another package's source. On the second occasion the
changelog was also cut one shard per bullet, to match the list entry it was
added to.

The trigger is that `doc-shard-cli --shard` refuses any path that is not in
`DOC_SHARD_PLANS`, and "use the repository tool" reads as "add the path".

### Why that list is not a repo-wide plan

`DOC_SHARD_PLANS` is the set of documents that the CLI itself manages: the ones
it may write, render and check. It exists for the human-language documents and
a few others that opted into that checking, chosen by measured contention. It
also works as the CLI's write allowlist. `origin/main` has about 500
`CHANGELOG.d/_meta.md` directories under `code/` and about 130 `CHANGELOG.md`
entries in that list, so most sharded packages are not in it.

### Correct procedure

Follow commits `86b94877564` (49 changelogs) and `81711cd6995`
(`typescript/lz77`):

1. In its own commit, call the exported `docShardContents(text, plan)` from
   `doc-shard.ts` with `headingLevel: 2` and `newestFirst: true`. It returns
   `_meta.md` plus one shard per `## ` section. Write those into
   `CHANGELOG.d/` and `git rm` the monolith. Change nothing in
   `human-language-data`.
2. If `git diff --check` reports a blank line at EOF, add
   `<package>/CHANGELOG.d/*.md whitespace=-blank-at-eof` to `.gitattributes`.
   Do not trim the shard.
3. Search for readers of the flat path before you delete it.
4. Add your own entry as a new shard in a later commit, with the same heading
   level: `NNNNN-SLUG-HEX8.md`, where `HEX8` is the first eight hex digits of
   the SHA-256 of the exact heading line.

### How to verify

The render must equal the original byte for byte: `_meta.md` first, then the
shards in descending rank.

```bash
d=code/programs/typescript/<package>   # or code/packages/...
cmp <(cat $d/CHANGELOG.d/_meta.md $(ls $d/CHANGELOG.d/[0-9]*.md | sort -r)) \
    <(git show <commit-before-the-split>:$d/CHANGELOG.md) && echo equal
git diff origin/main...HEAD --stat -- code/packages/typescript/human-language-data  # empty
```
