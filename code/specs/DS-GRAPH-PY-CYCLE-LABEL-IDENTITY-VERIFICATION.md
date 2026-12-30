# Python Graph cycle label identity verification

Status: independent pre-merge exact-tree review passed at `4e136b02`;
reviewed current-main merge `7e9d9d83` completed. Release preflight pending.
Source base:
`main@8de2f78a9f8f261d54f2df549ebdfe5b04a5956f`; tracked defect
[#24351](https://github.com/adhithyan15/coding-adventures/issues/24351).
The spec is `DT00-python-graph-cycle-label-identity.md`. Its reviewed spec
commit is `65e0a5d5`; separate byte-exact changelog migration is `c87c270e`.

`has_cycle` now stores parent presence explicitly. A return edge denotes its
parent when labels are identical or equal, matching Graph's Python hash-key
semantics. The public API, Graph storage, exports, and BUILD files are unchanged.
The source/model staged tree `cf078d30` covers `algorithms.py` and
`tests/test_graph.py`. A separate reviewed metadata-normalization commit
`90347479` added only blank separators to the two migration registration
files, making their blobs byte-identical to queued Python articulation.
The receipt-inclusive staged tree before this final evidence update was
`5623f661`.
The rank-00170 shard follows a full local/open-PR/warehouse rank audit:
00160 collides with `warehouse/python-concurrent-adjacency-reads-stack@37c1aafd`.
The collision is recorded on issue #24351 in comment
[#8223360876](https://github.com/adhithyan15/coding-adventures/issues/24351#issuecomment-8223360876).

## Bounded verification

- The independent test-owned integer-index/union-find model enumerates 1,024
  four-node edge masks in both representations, including `None`, one reused
  NaN, loops, and zero weight. It checks 128 seeded 64-action byte histories
  with a persistent expected edge map, direct distinct-NaN/equal-rendering
  cases, and a 12,000-node path plus closing edge.
- The same model acceptance predicate rejects a fabricated extra cycle and
  an actual stale answer after adding a closing edge. A direct query checks
  node/edge snapshots before and after. This is finite evidence, not a proof
  for every hashable label, graph, or concurrent mutation.
- The replay excludes only `remove_edge(nan, nan)` because Graph storage has a
  separate defect tracked by [#24352](https://github.com/adhithyan15/coding-adventures/issues/24352).
  Every other generated remove action remains in scope.
- Official Python graph BUILD passed 175/175 (log SHA-256
  `e3dbfadabf469f9854405f1996d668d4f67c534a867a738eb8204ceae9dfda03`).
  Ruff check/format and strict source MyPy passed. Coverage passed 175/175
  with 96% package total and 94% algorithms module (report SHA-256
  `f2f6112c51ffa068e51d38f28d9b244cdb0891e96c1629dff87c3fead0ea3384`).
- An exact old-main `algorithms.py` mutant in a copied package fails six
  new cycle tests, including both representations of the `None` self-loop
  and reused-NaN path (log SHA-256
  `91d9d247d2c3fc4426150a8a156cc7052fa9ec88577b0af6f882d7cbc59421bf`).
- A noneditable wheel (`5f3a3618e138b83ceff1e2436cb9c9043acd0b7cb4f91406dc89bf45925cdbf0`)
  installed in an isolated environment passes an external consumer using
  both representations (log SHA-256
  `9f1498b9f76af57b4429c3bbaf2b7055a346220de962d5dd1c665250b079e025`).

## Repository gates and release boundary

The receipt-inclusive full-tree sim `708a25a6` has tree `5623f661`.
After refreshing only the ignored rendered changelog, compiled global
doc-shard check passed with empty output (SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
CI-S20 returned zero with inherited warnings (log SHA-256
`556f548f7c9a490226bb3cca08afc3f907882a9244fca351d3ee45461766cb71`);
source-boundary check passed with empty output. The exact-main human-language
corpus guard has one inherited engram-docs comment-only failure in four tests
(log SHA-256 `64766eed95f85f3145a6fd492ed874a8008387dc31003ae0d085ff4c7a5cee8f`).
The reviewed `warehouse/corpus-comment-only-main@62a4ae10` is a release
prerequisite. Disposable clean merge `7eb8d110`/tree `13c16aef` joins that
classifier with the unchanged source/test blobs; its corpus guard passed 6/6
(log SHA-256 `501230d2204f1995e6fa48ec99177cb1d2f213eaf5d9762687af99426a8775cf`).
That is integration evidence, not an exact-stack pass or a merge.

Normal validated feature-only planning against metadata parent `90347479`
found 6,539 packages, one changed and 206 affected; orphan checks passed and
all 33 special jobs were false (log/JSON SHA-256
`b2ba011e1498f0429fdc35f8e9d87f940d5d519f977321b3c1851f90754e3b68` /
`a9c60969a0b0813748339a44411d9a76dbf2b34cc5499f93bca743ed80370cfa`).
The combined plan against original `main@8de2f78a` found 6,539/two changed/214
affected, with only human-language-corpus true (log/JSON SHA-256
`19b98c503249c8c352240dfc4e1c87fb412e41dfdca0b9c8cbb0547e35167b00` /
`c94297c664f3aef3d7ed1eb8eaee4e0a75b6699dfbb3a7256e6e4f4421bdb2b9`).
Fresh `main@a9625f6f` has no Python graph/shared-metadata path overlap; its
disposable clean merge `1260c21a`/tree `e021c340` keeps the source blobs.
Renewed global shard/CI-S20/boundary checks passed. A normal validated plan
against `a9625f6f` again found 6,539/two changed/214 affected and only the
human corpus job true (log/JSON SHA-256
`2c38709ea1a285d779bdce13938dc7472c672cb505ad06e0c2a215526cfa7ea0` /
`40c2f0acc5eb1d495578112418e8836ef083c21eb79b0ad57e68b0ef469867de`).
The actual reviewed merge `7e9d9d83` has feature parent `bc2a09aa`, main
parent `a9625f6f`, and tree `8793418f`. Its 32 incoming Rust chief-of-staff
and D18S paths leave Python source/test blobs byte-identical to the reviewed
feature; the worktree is clean. The exact merged-head full-tree sim has that
same tree; global shards/CI-S20/boundary checks passed. Its normal validated
plan again found 6,539/two changed/214 affected and only human corpus true
(log/JSON SHA-256
`297b9383b486ea3d63783d15efb0da60c5b95483af08f355070b51441c0eec7e` /
`40c2f0acc5eb1d495578112418e8836ef083c21eb79b0ad57e68b0ef469867de`).
The disposable P0 combined normal plan found 6,539/two changed/271 affected,
with contracts-adj-stdlib and human-language-corpus true and all other 31
special jobs false; it selected repository-wide products inputs from the P0
classifier change (log/JSON SHA-256
`1be79a6b1faa2d396b5f4ef2618597d78bc65f256eab4771381ba5d2be146a61` /
`1f9668fc33bdd7f1869ac865770387641aed1ee52ccb8a6af7ce0328e92c6ec0`).
These are CI selections, not executed Windows or corpus jobs.

SAT was not run: the finite union-find model is a direct independent oracle
for the tested simple undirected edge sets. It does not establish a general
proof. The branch must pass exact-tree independent review, CI-S19 security
and preflight, remote blob/tree verification, and the #23732 queue protocol
before a PR. The queued Python articulation branch changes shared
changelog/metadata but not this algorithm; the unqueued Python bridges branch
overlaps the algorithm/tests and requires an explicit release restack later.
