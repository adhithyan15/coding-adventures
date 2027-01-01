# TypeScript separate-chaining hash table: main replay receipt

Issue #24525. The release branch is
`warehouse/typescript-separate-chaining-sharded-main-24525`; its interim
reviewed remote head is `6f0b4b269fff70bc32b0a7f15088ff07f60d1742`
(tree `075d7d3d7c36c7dcb6a647841303443f33ffbef7`) on
`main@c1929fc4d83ce06c3659d2fad00028ac75413497`.
The prior `warehouse/typescript-separate-chaining-latest-main@f48624c68e2ecbc324743fe9affdc44cc1d3f823`
and its OA/mutable descendants remain untouched. This branch has three ordered
commits: corrected DT18b spec `da34fed4`, historical migration `b38de90a`,
then feature replay `6f0b4b26`.

The main hash-map monolith blob `c6a83a08f8a396ebe4e89d8c33475dc7253f7721`
(501 bytes, SHA-256
`93e9b1c6eeefd08938f381c8e1863b35415f0940f2b7d1b54a38f74868f8082a`)
is reconstructed byte-for-byte by `_meta.md`, 00020 Unreleased and 00010 0.1.0.
Migration registers the doc plan, floor 1, Books shard glob and tracked aggregate
guard. The aggregate is ignored and untracked. The new 0.2.0 note is a separate
rank 00030 shard. Both `git merge-tree --write-tree` orders with reviewed Books
prerequisite `559e4fca0f5831863dc1555e4427a65302a9d48c` succeeded without
conflict at identical tree `c984616fd0e319e679f7d924a6bef278aa3d1a5a` on
the migration head. The feature head `6f0b4b26` also merges in both orders
to identical conflict-free tree `3939dc2df4808a392326f9ec838df6d22dd3ac29`.
No prerequisite ancestry was imported.

The mutable table source blob
`3bdbfde469bfd7c7075efdea7524aec601429f5b` and test blob
`91105d7d956f18d08e2fcdd3981440fc0f75a08f` are byte-identical to the
reviewed old feature. The only necessary manifest delta changes npm `files`
from generated `CHANGELOG.md` to committed `CHANGELOG.d`. The immutable
`HashMap` API remains present; `delete(key)` on the mutable table returns a
boolean, as corrected in DT18b.

## Exact local evidence

- Node 24.22.3 hash-map `BUILD`: 17/17 tests. Aggregate coverage 96.21% lines,
  97.14% branches, 95.74% functions; mutable table 98.73% lines, 98.18%
  branches, 100% functions. The existing suite includes independent native-Map
  histories, custom-equality histories, seeded 2,048-action replay and a
  fabricated wrong-answer rejection. These are bounded checks, not proof.
- `npm pack` generated SHA-256
  `93a54fd3ad830af2698395ca5fd9ff54de82f217b1555cfeab8aa75b64103380`.
  Its 18-file inventory includes all three ranked shards plus `_meta.md` and
  the declaration files. A separate tarball-installed strict NodeNext consumer
  (`strict: true`, `skipLibCheck: false`) typechecked and executed the mutable
  deletion and immutable API checks.
- `git diff --check` passed on staged migration and replay trees. Independent
  migration, source and interim CI-S19 security reviews passed on the exact
  objects above. CI-S19 scan, private-item and trigger gates passed before the
  interim warehouse push; remote head/tree/source/test/trailers were read back.

## Release hold and next gates

CI-S20's exact Git-index check was attempted from this partial clone and stopped
after more than six minutes while `git cat-file --batch` awaited missing
promisor blobs for the repository-wide scan. It produced **no verdict**. The
full doc-shard suite needs all tracked document inputs and has not run here.
`sync-boundary --check`, the corpus consumer, the normal Go plan and the three
dependent package BUILD/BUILD_windows sequences have not been rerun on this
new branch. The old branch receipt records prior dependent tests but does not
substitute for exact new-tree gates. No SAT proof, native Windows execution,
hosted CI or PR is claimed. Complete these gates in a full source checkout,
refresh this receipt, obtain new exact-head review, then run CI-S19 preflight
before requesting a queue slot. OA and mutable descendants must restack after
this new parent is merged; do not queue them ahead of it.
