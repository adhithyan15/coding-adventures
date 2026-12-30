# TypeScript Graph articulation current-main restack — bounded verification

## Source and scope

This warehouse branch starts at `main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`.
The independently reviewed historical branch is
`warehouse/ts-graph-articulation-main@8b725faf820eb0217f35180ca8e280d13950eaa8`
(feature commit `86640979ee70ac0c7bd83fbb0cc6834783a593ac`). The current
main's Graph, algorithms, index, ordinary test, BUILD, Windows recipe and
tracked changelog blobs equal the historical feature's source parent. The
separate restack lineage spec was reviewed at staged tree `f7e6127864e9d4516bd170def25b18d177a65378`.

Separate migration commit `2191c6d36fbd0ad357ace4016d3d6d03f84c9255`
split the graph monolith into seven ranked bullets and `_meta.md` while
preserving current main's unrelated shared metadata. The parent tracked
changelog and ignored rendered view both have SHA-256
`720c7b44dbbda315fa01713cac002efa04a616cc1dfeca1c9156e5d9a099cafd`.
Scoped/global compiled shard checks and focused doc-shard CLI typecheck had
empty PASS logs; CI-S20 reported no new violation (log SHA-256
`dacbc68a29739f3adf9c5381d13d7ea3853b0ec54f5099f2ad5ee39b5f643f47`).
The whole human-language-data TypeScript build has inherited unresolved
paint-package dependencies and implicit-any errors; its emitted CLI ran the
shard gates. This receipt claims the focused typecheck, not that whole build.

The seven package paths at early-reviewed staged tree
`a0c5981420c071be163d550de2961d222bb306cc` are byte-identical to the
historical reviewed feature blobs. The original DT00AA contract spec was
restored byte-for-byte from `0e2e880f6b` and is historical context for this
restack. A separately reviewed, conflict-free merge commit
`1e7e0a80fbdc985ea805ce07d67c0283806923c4` brings in fresh
`main@8c166f97d2101c97baced703af671b4c0aac1347` (tree
`6284c6e7cbf3029481fe8aff8609f242b4e912f1`); its 71 incoming paths
have no overlap with the restack's scoped paths. Graph storage, package
manifests and both BUILD recipes are unchanged.
Complete package source simulation `e8ac3863b78d29d3da214e1efb740c71b54ec398`
has tree `a0c5981420c071be163d550de2961d222bb306cc`.

## Executed package evidence

Node 24.22.3 and task-local Node 22.24.0 ran the exact graph `BUILD`: each
passed 147/147 tests, with 98.68% lines, 96.76% branches and 100% functions
on the graph source coverage scope (log SHA-256
`c90a8159debccffa676b4e49a0c81877608a663eb0070dea7b9d61619f993c29` /
`622c8176e1a1a49ed6074b16c6a1d5f655c5d7f710815d12ca9f7043b99370fe`)
on the refreshed complete receipt simulation described below.
The test-owned vertex-deletion component model compares 1,024 five-node
edge masks in both representations and registration orders (4,096 states),
256 seeded 32-step histories per representation, and 256 replayable 16-byte
histories. Direct cases cover SameValueZero labels, distinct equal-display
objects, null/undefined, zero edges, loops, isolates, deletion/re-addition,
and a 12,000-node list chain. Seed 91 replay passed 10/10 targeted tests
(log SHA-256 `1221108aab0a26f8b87657ecb8927ab6ddf120ca7e13a2c12b8b90301a90baf6`).
An isolated source-copy root-child `> 1` to `> 0` mutant compiled and its
targeted test suite failed as expected (log SHA-256
`3b2d996ac30766344512b0b713ae0b9cb586d1453888d37f8fc0f7a3960f52af`).
The strict external NodeNext consumer packed and installed the package
offline, resolved it from `node_modules`, and passed on both Node versions
(both logs SHA-256
`ef59bf8d3232ceda06b6bb31ae35d1d71bb199a03999089ea3e2ca8a84ce496c`).

## Global gates and release boundary

On the refreshed complete receipt simulation, scoped/global compiled
doc-shard checks passed with empty logs, CI-S20 found no new violation (log
SHA-256 `46954861e8e0a44b2a35fb5f51bddd63c8817308c142f0b38262639a0623fcbe`),
and boundary sync tests passed 45/45 (log SHA-256
`e8a6ee9429cdbedd6189fe74c682bd8f2e28acfe9847de84b2163602b7b64bb4`).
The production `sync-boundary --check` passed (log SHA-256
`7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`),
as did the vitest legacy policy against `origin/main` (log SHA-256
`17154eff7986807858e095b9a2bb36354991c43237345e348c3c4ebfff8e5080`).
The non-execution build-tool conformance corpus passed 107/107 tests
(log SHA-256 `2c0456d3e5241b4812576d15953acfc04c668cf45d50d6a00142ac378b037953`).
The exact refreshed stack's human-language corpus guard fails one of four tests
on the inherited engram-docs comment-only false positive (log SHA-256
`06cff3381d317f2c34398fd99c374a48a3086910e7dfc491d0612abd1a37a514`).
A disposable merge of refreshed receipt simulation with independently
reviewed P0 classifier `62a4ae10442c7fea45c9475d327f90254108954f`
produced commit `585751eafedcfa1ead2b7468b6121fbeabde591e`, tree
`8b7dc0fdadd6724a432ce7b3ae20b740dcd81d2a`, and passed all 6 corpus
tests (log SHA-256
`30a76e646b0bf9dbf3f720446c4a8dbfaab76df8319fb6399f2582c13f6fc225`).
Its Graph algorithm blob `4b5a1666` and detector blob `cc10f62d` equal the
respective reviewed parents. This is integration simulation, not an
exact-stack corpus pass or a merge.

The early normal validated feature-only plan against the migration parent
found 6,538 packages, one changed and two affected, all 33 special jobs
false, and orphan checks OK (log/JSON SHA-256
`5d4bd39a031d3b190e6bd34f90e06d3bcadb7c3f3a2e967d53fc045f2574222b` /
`ca1d9416205afbcb7a131abe9ab19f6918b5e1bea5c761e6393ae582222d3329`).
An early combined plan on disposable merge `ed5f65fe9e5f664e3b59732fce8a61893fa4f4e0`
of source simulation with fresh main had tree
`088e83967cd4e7e519394cffb30c191a4d8e9af7`, 6,538 packages, two
changed and 67 affected, only human-language-corpus true among 33 special
jobs, and orphan checks OK (log/JSON SHA-256
`7edf372c23be691ee2fa04839aaf89839726984c8c8975b8448227e4c40027e5` /
`c7b3d9028d73ec779662e4e3e7ad898cc8650bac29602fa526b04fa9dc14e016`).
These are plan selections, not executed BUILDs. Complete refreshed
receipt simulation `a2d77e0696e8e7c41c791b8193ddfbb8b3ac9577`
has actual merge parent `1e7e0a80fbdc985ea805ce07d67c0283806923c4`
and tree `6ab1db42274f18a46aa97aacf0cb2c591293ad25`. Its normal
feature-only plan against that merge parent found 6,538 packages, one
changed and two affected, all 33 special false, and orphan checks OK
(log/JSON SHA-256
`16547dfcca7784ade08ab611fd587eca1beba2a335a5a925179ff0f51b586077` /
`e763c4f016bcfa6294167cd8e39a3febbb5dd4d24925655481adb542aa9a581f`).
Its normal combined plan against fresh `main@8c166f97` found 6,538
packages, two changed and 67 affected, only human-language-corpus true,
and orphan checks OK (log/JSON SHA-256
`9b70d048a5706343c966133e2e041aa2d5d70b5c4a06944391d26a921c0c9a75` /
`c7b3d9028d73ec779662e4e3e7ad898cc8650bac29602fa526b04fa9dc14e016`).

No native Windows BUILD ran; the unchanged Windows recipe supplies recipe
coverage only. Finite enumeration, fuzz and the deep chain are bounded checks,
not a SAT/SMT proof or a universal depth guarantee. No hosted CI, PR, merge
or queue request is claimed. The separate P0 corpus fix remains a release
prerequisite. The held TypeScript bipartite branch needs a later README/index
restack after articulation delivery. Independent correctness/security review
passed the exact staged tree `46c88826c6f2162f9cf4f231f14f9869fd1e42c2`
for warehouse delivery. CI-S19 history/security, warehouse upload, remote
verification and read-only preflight remain pending.
