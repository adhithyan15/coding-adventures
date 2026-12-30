# TypeScript graph articulation points — bounded verification

## Source and scope

This warehouse branch starts at `main@550e1005e859183978cffd09cc466b5357feb2a3`.
The source-pinned ordinary `algorithms.ts` blob `fb5c62b2` had no cut-vertex
query; `graph.ts` blob `810da224` supplies identity-preserving Map/Set nodes
and presence-aware list/matrix neighbors. The spec-first commit is
`0e2e880f6b6df314167689b2c897ce902e4521c8`. Separate migration commit
`d01fd69f01db8a48f44d8285dd1d825da9731909` split the tracked
TypeScript graph monolith into seven ranked bullets and `_meta.md`; the
ignored rendered view and parent tracked monolith both have SHA-256
`720c7b44dbbda315fa01713cac002efa04a616cc1dfeca1c9156e5d9a099cafd`.
The feature adds only an opt-in iterative `articulationPoints` export, tests,
consumer fixture/script, README text and one rank-80 shard. It does not edit
Graph storage, package manifests or either BUILD recipe. Complete source
simulation `2c91ff6267b6e211ecf367c60ca74e6e94977e91` has full tree
`8bf27f005e72dc8393fc3676ff87bc5f2d060813`.

## Executed package evidence

- On Node 24.22.3, the exact graph `BUILD` passed 147/147 tests and verified
  source-mapped coverage: 98.68% lines, 96.76% branches, 100% functions
  (log SHA-256 `dc9f0b6dbd77c1c4c647456aa8c824072403cdb682b6392243b46d7234b5015a`).
  On task-local Node 22.24.0, the same `BUILD` passed 147/147 with the same
  coverage (log SHA-256 `8ea23837d1950feb1917a51efb4e23487a14c6302220ee43618f675f075f865f`).
- The test-owned edge set and vertex-deletion component-count oracle compare
  both representations over all 1,024 simple-edge masks of five nodes and
  both registration orders (4,096 graph states). Independent 256 seeded
  32-step mutation histories per representation include node/edge removal and
  re-addition; a separate 256-seed ×16-byte corpus per representation is
  replayable with `GRAPH_ARTICULATION_FUZZ_SEED`. Seed 91 replay passed (log
  SHA-256 `cd48db755298173f2502608619ed826dd26b83164c234d901ff670e886dfa768`).
  Fabricated skipped and stale results are rejected by the same model
  predicate. Direct tests cover null/undefined/NaN, distinct equal-display
  objects, zero weights, self-loops, isolates, and detached result sets; a
  12,000-node list chain checks nonrecursive depth.
- A copied emitted-package mutant changing the root-child rule from `> 1` to
  `> 0` fails ten targeted tests including the independent finite oracle
  (log SHA-256 `5fd5fbdeccc8120e3e8361017e28284afb69933228f29e03af55633d0930c7ba`).
- The package-owned consumer packs graph and disjoint-set, installs both
  tarballs offline in a fresh external module, compiles strict NodeNext and
  checks installed resolution, object-label identity, zero weights,
  self-loops and deletion in both representations. Node 24 and Node 22
  consumer logs have SHA-256 `ef59bf8d3232ceda06b6bb31ae35d1d71bb199a03999089ea3e2ca8a84ce496c` /
  `a644e84ed34e75284a2ca9f4d20a963e98bfcaaea78209f90cbf6a3833f19866`.
  Packed disjoint-set/graph tarballs have SHA-256
  `eaa9328b1b2a7490c70c17816012fda86ff993bcb00fd5ba4d01b9b7f5d3b893` /
  `ad00f069f7a2471a8588fd76ee237c46f079691027766009ce6115e6df8932fb`.

## Global checks, plans and release state

On complete source simulation tree `8bf27f005e72dc8393fc3676ff87bc5f2d060813`,
scoped/global compiled doc-shard checks passed with empty logs (SHA-256
`e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
CI-S20 found no new violation (log SHA-256
`434e5fdbc9df6223021a310fa77daeee7554c7346f9a4ce9fa194b7ffa4a504b`).
Boundary sync and non-execution build-tool corpus checks passed (log SHA-256
`7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734` /
`7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
The exact stack's separate human-language corpus guard fails one of four tests
on the inherited engram-docs comment-only mention (log SHA-256
`33a987128378dd8ce789aa5411fc78888d91dfbf672dab4bcd499ec693340c4c`).
A disposable merge of source simulation `2c91ff62` with the remotely reviewed
P0 classifier `62a4ae10` produced commit `1be99b0da3576c0b4a7bbb895bffdc5c73046117`
and tree `bbf0e7b691b12f85a2b42e28de10ac7a0bf8fe43`. The Graph source and
classifier blobs match their respective parents; that simulation passed 6/6
corpus tests (log SHA-256 `0c24bdfc1ca72f4935e80d1d89a93c95f900fee30cbb8f5d9eb9fb119ad2d843`).
This is integration evidence only, not an exact-stack pass or a merge.

Complete-tree receipt plan simulation `9e9e4c6e75fd3b467e8792d282c6ea77234249db`
has actual source parent `2c91ff62` and tree
`02c4a3b1484cd6f54b3fa010f12cdc4022e5b674`. The staged package blobs
match it; only the receipt plan account differs. Its normal feature-only plan
against migration simulation `010bce468f` found 6,538 packages, one changed
and two affected, all 33 special jobs false and orphan checks OK (log/JSON SHA-256
`21cc9efc85bfd5f0de2d40491cdaecd09801285d52acd820ff3bf31017b48c58` /
`f4de9b059a2dc67b5bbfdf35dfb12abf130847af5c3ec41d97f791f819e0f2c0`).
Fresh main advanced to `d65dbbe250ab59845da927bf2b9a7f9d8af14d3b` with 130
changed paths and no overlap in this branch's scoped source/metadata; a clean
merge-tree had tree `00ffba7d21b6bd73ad9dba18c271c223c9e3954e`. The normal
combined plan against that fresh main found 6,538 packages, two changed/ten
affected, only human-language corpus true among 33 special jobs, orphan checks
OK (log/JSON SHA-256
`099b3bbcbec75bbfc1c41a9c59afb07e32b386fc3074c81fe06ab4fcdca4801a` /
`692fbf8eeb3c37067f72182d3679ea3125991ddf20ce9d6a0fe78102599cdbbf`).
Affected closure and job selection are plans, not executed BUILDs.

No native Windows recipe ran; `BUILD_windows` is unchanged and would pick up
the same test glob. The finite model, seeded histories, byte corpus and deep
chain are bounded checks, not a SAT/SMT proof or all-schedule guarantee.
Independent correctness/security review passed the exact staged feature tree
`022fe339a4eed761c56d54a113b764d9624aca6a` for warehouse-only delivery.
CI-S19 history/security review passed for exact implementation commit
`86640979ee70ac0c7bd83fbb0cc6834783a593ac`. An independent fresh remote
fetch verified that SHA, tree `ba5e3c042317278232db8e1b648f62b70ad7dd0f`
and all reviewed source/test blobs at
`warehouse/ts-graph-articulation-main`. A separate normal validated docs-only
metadata plan on disposable commit `46fe08b944602d405a73b220521350869ba2fd43`
(parent implementation `86640979ee70ac0c7bd83fbb0cc6834783a593ac`, tree
`8d9a04fdc07af9ab40d92a8aeba7eb2fb0c6536e`) discovered 6,538 packages,
found no changed or affected package files, selected none of 33 special jobs,
and passed orphan checks (log/JSON SHA-256
`9780ddc22f18c8811edc733dc77978da745b128cfbeb11d8dac99485ee4be815` /
`f3c344d03f6d86775646deceb26bb6126359add73a92c038a1b8c9e76758a9ee`).
Independent review passed the exact staged docs-only metadata tree
`47beea584a9a7fa835bed7d01231214e17693701`; metadata CI-S19 and final
remote verification remain pending.
PR, hosted CI and merge remain pending. The separate P0 corpus-fix
request is queued; this branch makes no second request while that prerequisite
remains unmerged.
