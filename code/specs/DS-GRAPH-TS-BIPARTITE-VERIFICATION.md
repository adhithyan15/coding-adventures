# TypeScript Graph bipartite query — bounded verification

## Source and scope

This warehouse branch starts at `main@9f8f2798a59229d75d2b97f9554ae24f99dc265b`.
The source-pinned ordinary Graph uses `graph.ts@810da224` and has no
bipartite query in `algorithms.ts@fb5c62b2` or `index.ts@4f1389a6`.
Spec-first commit `73c551ae39d67bc206e24d11981abb1d278596c6` precedes
separate reviewed changelog migration
`e58f6806424360848fad05a8645b4f7ef97eee47`. Its rendered ignored
monolith and tracked parent both hash to SHA-256
`720c7b44dbbda315fa01713cac002efa04a616cc1dfeca1c9156e5d9a099cafd`.
The feature adds an isolated boolean query, an index export, tests,
copied-package consumer, README text and one rank-90 shard. Graph storage,
`algorithms.ts`, manifests and both BUILD recipes remain unchanged.
Complete tested source simulation `c45466ccba39ae08bb461dedc7014081ea55ad14`
has tree `33de22242f997f763d3220b70530a517966c0ccc`.

## Executed package evidence

- Node 24.22.3 official `BUILD` passed 142/142 tests and source-mapped
  coverage 98.64% lines / 96.68% branches / 100% functions; the new
  `bipartite.ts` has 100% lines and branches (log SHA-256
  `99d661d154a526aff399c9ea6092caaa9c4e46d456ed70eae8495a0f97ea6dcd`).
  The same recipe on task-local checksum-verified Node 22.24.0 passed 142/142
  with the same coverage (log SHA-256
  `f44b4073d769e6c197effb8fa7e8db684448fce2525aba9dac6eef9a1a48d38d`).
- A test-owned unordered edge table and brute-force two-color assignment
  oracle cover 1,024 five-node masks, two registration orders and both
  representations (4,096 graphs). Seeded 128 × 24-step mutation histories
  per representation and a separate replayable 256 × 16-byte action corpus
  per representation use the same oracle after each step. Fabricated extra
  and stale/skipped outcomes fail the same acceptance predicate. Direct
  cases cover distinct equal-display objects, symbol, NaN, signed zero,
  null, undefined, zero-weight edges, disconnected self-loop, deletion and
  re-addition. Before/after detached adjacency checks exercise nonmutation;
  a 12,000-node list chain exercises depth without recursive stack use.
  Focused log SHA-256 is
  `d686c70cb4735606409e3f03a018a76cf1ed181db5314695def181e009fb99b4`.
- A controlled color-conflict mutant (`===` to `!==`) failed all five
  focused tests under the same oracle; the original source was restored
  byte-for-byte (mutant log SHA-256
  `e07b61adf2ce0dc3ef6972b8df4c8e175e73bbbc22305e5e83135e7fff279500`).
- The package-owned consumer packs emitted graph and disjoint-set tarballs,
  installs them offline in a fresh external module, compiles strict
  NodeNext, resolves the graph from `node_modules`, and checks both
  representations, object-label distinction, zero, odd cycle, self-loop,
  NaN and signed zero (log SHA-256
  `de760bb90f30944a407026cf7cebf3035d212cfc150e2694c251b27871ffeb68`).

## Global checks and release state

On the complete source tree, compiled scoped/global doc-shard checks passed
with empty logs (SHA-256
`e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
CI-S20 found no new violation, with inherited stale warnings only (log
`dacbc68a29739f3adf9c5381d13d7ea3853b0ec54f5099f2ad5ee39b5f643f47`).
Source-boundary and nonexecuting build-tool corpus checks passed (log
SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734` /
`7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
The exact stack's human-language corpus guard fails one of four tests on
the inherited engram-docs comment-only mention (log SHA-256
`2c0d333eefa99f476f8eedcff783d1c60c1a0711686f0cb66906d3f1002a0a18`).
A disposable clean merge of tested source `c45466cc` with remotely
reviewed P0 classifier `62a4ae10` produced `ce4bfed744f58c9d9db3f8af5dec364eb850c794`,
tree `5943e85c2b22bbc655a7b6118b4ab70b1560b7fc`. Its query and
detector blobs match their respective parents; human corpus passed 6/6
(log SHA-256 `8a9ab4f29e674d51e49828294a37f8907524ae7fcedf64328088b07182c256bf`).
That is integration evidence only, not an exact-stack pass or merge.

Normal validated feature-only planning on the complete source simulation
against migration parent `e58f6806` found 6,538 packages, one changed and
two affected, all 33 special jobs false, orphan checks OK (log/JSON SHA-256
`35c5ce6e66a2ff3611865787727ff341b2d22b754981ba21f5210b4d7a90cdcf` /
`9cb520505f9e170e74d96ec87090a792f9ee8cc97941e4c324ba7ac583ff5a1c`).
Fresh main advanced to `cd25f1c959038d253d99e8a5962073ce7cfae4cd`
with no scoped-path overlap; its clean combined simulation
`3b298f48296792dfb1913ec163ab97dedd0e6645`, tree
`26ea59d22f03dc540e9dff4a19c437e484b0ec8f`, yielded 6,538
packages, two changed and ten affected, human-language corpus true and
the other 32 special jobs false, orphan checks OK (log/JSON SHA-256
`b934ac0cde227de1b53b67511d73501f30452530288aec0b43d9330baad408f4` /
`8b6f99c5c40a23048b74f718a9b27fbb0ca8121f6ce719ef4660e3ad01a6bb80`).
Planner selections are not executed BUILD results.

The receipt-inclusive disposable simulation `5ddd5c5d4a74eaa78e4034310f9d3133a1b03bf2`
has source parent `c45466cc` and staged tree
`23ad285242f6af3d4fc9b312a941b5e81936f326`; only this
receipt differs from the tested source tree. A normal validated
feature-only rerun kept 6,538 / one changed / two affected and all 33
special false, orphan OK (log/JSON SHA-256
`712ff37f9fb5bbb4f0ab35080296629bb0d777bd2412917d7f27e1ad4c85a2f3` /
`9cb520505f9e170e74d96ec87090a792f9ee8cc97941e4c324ba7ac583ff5a1c`).
Fresh-main receipt integration `b988a1aa30a8365ca91b012245e0bc7df64d05cd`,
tree `eaa9910f85abc33931dc264949c43fa6cd0c1d2e`, has parents
`cd25f1c9` and `5ddd5c5d`. Its valid normal plan kept 6,538 / two
changed / ten affected, with only human corpus true, orphan OK
(log/JSON SHA-256
`79c6a08377f4d5fee028cad085400f1a0f6785e12627ec32c9363083a3feb5af` /
`8b6f99c5c40a23048b74f718a9b27fbb0ca8121f6ce719ef4660e3ad01a6bb80`).

No native Windows recipe ran; unchanged `BUILD_windows` uses the same test
glob. A finite two-color SAT encoding is feasible, but no solver run or
certificate is claimed. Independent exact-tree correctness/security review
passed at `32d5dd844ff67ee4549fad20b204943b1fb1b0e4`. Exact-SHA
CI-S19/security review passed implementation
`7500face86b3c75e7ce5f98d9320f8eb03ed2980`: its full scan log
SHA-256 `1a0a211caa5e869910ae6757460ef608a1a0775397b4eccaa2c6770e9ce49530`
contains eight generated Codex author/committer mail hits over four
commits and no other output. Private, trigger and open-PR checks passed.
The one-time authorized warehouse push and fresh independent fetch
matched that implementation SHA and reviewed tree `ab223512124bc890c08c2f50f66d08a6021f11a7`
byte-for-byte. This docs-only metadata pin and its final remote check
remain pending. PR, hosted CI, merge and any second queue request
remain held for the P0 corpus release sequence; the shared index
export also needs later restack with held articulation.

The docs-only metadata simulation `96a276ee8b8a183dd08d62f8a47c38f9cb20a157`
has exact implementation parent `7500face86b3c75e7ce5f98d9320f8eb03ed2980`
and tree `bf5f072a205a9233e79f72e359e5a81abc04e42d`; the live stage
differs only in this receipt's plan account. Its normal validated
plan found 6,538 packages, no changed package files, zero affected,
all 33 special jobs false and orphan checks OK (log/JSON SHA-256
`ecf3333a9d9ece51ab0bac7abed6b1a08e46285f2c50cbf5c4dcac0806ef1eef` /
`a3e4194a01a2f7fc8ce5f451d7d1afccc47a8d98c6ab8be6e090e5c31d756600`).
Independent final docs-only review passed at staged tree
`74e10dd31cc1c59aebf2e103464dba26aca5e2ab`; metadata CI-S19
and final remote verification are pending at this review boundary.
