# CI-S20: Close the dual-format changelog gap

Issue: #24281. This is a narrow extension of
`CI-S20-sharded-changelog-ratchet.md` and CLAUDE.md rule 12.

## Pinned defect and priority

At `main@a9625f6f09e6bf73f5b7962adbda078a85f8a2dd`,
`code/packages/go/graph/CHANGELOG.md` (blob `95b7612d`) coexists with
`CHANGELOG.d/_meta.md` and `CHANGELOG.d/bridges.md`. In
`code/scripts/changelog_shard_core.py` (blob `fe9c0d83`), `survey` subtracts
every package with a shard directory from the monolith set. A later append to
the tracked Go graph monolith is therefore invisible to R3. An executed
disposable main-based append must demonstrate this false negative before the
guard changes.

The same pinned tree has three other inherited dual-format package directories:
`go/bitset`, `ocaml/historical-web`, and `rust/hw-proof`. The latter's monolith
is 47,410 bytes and its shard directory already repeats rank 00020. This item
does not alter their package histories. Record their migration debt on #24281.

## Contract

1. Keep the existing R1–R5 semantics and their baselines. Add a dual-format
   guard with no package-name exception list. Under `check --base-ref REF`,
   compare the checked tree to its Git merge-base with `REF`.
2. A package under `code/packages/` or `code/programs/` is dual-format when it
   has a `CHANGELOG.d/` entry and a `CHANGELOG.md` entry in any letter case.
   Fail if it became dual-format after the merge-base, if the monolith path,
   mode, or blob changed, or if a current monolith is not a regular merged
   file. Compare Git entries, not the checkout, so sparse trees are covered.
   Unchanged inherited dual-format entries pass only by exact path, mode, and
   blob identity; this is a merge-base ratchet, not a permanent allowlist.
3. A newly added shard beside a monolith, an append in any of the four inherited
   monoliths, case-only monolith rename, changed-byte delete/re-add, nonregular replacement,
   and moving a monolith to another dual package must fail. Removing the shard
   directory leaves R3 to evaluate the monolith. Sharded-only and monolith-only
   packages retain their existing behavior.
   A deletion and re-add with the same final path, mode, and bytes has no
   surviving tree difference from the merge base and is outside this guard's
   history-free claim.
4. Without `--base-ref`, the check cannot distinguish an inherited dual from
   a new one. It must report that limitation and identify dual-format packages;
   release/CI evidence must use the normal `--base-ref origin/main` path. A
   missing or unresolved requested base remains an error.

## Package migration, separately reviewed

Before enabling the guard, first normalize the pre-existing `bridges.md` into
a ranked level-2 shard in a separately reviewed changelog-only commit. Keep its
bullet body byte-for-byte identical and preserve the original full blob in the
parent. Then migrate Go graph's tracked monolith into ranked shards in a second
commit using `doc-shard-cli`. Prove two projections: the monolith-derived
shards alone render byte-for-byte to the original monolith blob, and the final
aggregate contains those original bytes plus the normalized bridge entry.
Do not claim that the final aggregate equals the old monolith, which did not
contain Bridges. Audit ranks against current main, queued heads, and warehouse
refs before choosing them. Do not edit `graph.go`, `BUILD`, or package behavior.

## Verification and release boundary

- Execute a normal Git-diff negative against the pinned old checker: append to
  the Go graph monolith and show it passes incorrectly. Then run the same
  production check against the new guard and show it fails.
- Exercise appends in all four inherited dual directories, new dual creation,
  case-only rename, delete/re-add, nonregular replacement, shard-dir deletion,
  and sharded-only/monolith-only positives. Include a control that the checked
  tree cannot self-authorize the violation through a baseline edit.
- Run focused unit tests, full CI-S20 on a complete exact tree, byte-exact
  doc-shard render, boundary and corpus gates, and normal validated Go plans
  for the migration, guard, and combined diff. Distinguish inherited failures
  and any registry self-selection. Use an independent exact-tree review and
  CI-S19 exact-head scan/preflight before warehouse release.
- Claims are limited to the executed trees and controls. This change is a
  documentation gate and package-history migration, not a graph API change.
