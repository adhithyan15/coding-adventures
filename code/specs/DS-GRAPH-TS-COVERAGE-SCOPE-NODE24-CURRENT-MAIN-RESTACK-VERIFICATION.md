# TypeScript graph coverage-scope current-main restack verification

## Result

**READY LOCAL — bounded restack and package gates passed.** Candidate
`codex/typescript-graph-scope-node24-current-main` is at
`958eccd61546c87d83696519176e8bdb18c8dfcb`, 15 linear commits after pinned
`main@2ccd41c7e61b08c8105159eb203890c3d57c5c15`. Its tree is
`72519cfd40a40b9e990601b73efc2d71fbc54386`, equal to the clean merge tree of
the pinned main and complete source stack. An independent durable review passed
the ref, tip, tree, commit-count, replay, and object-connectivity checks.

## Replay and object evidence

The isolated replay preserved all 15 source commits in order. Every raw
`git diff-tree` delta was byte-identical to its source commit, including modes,
statuses, paths, and old/new blob IDs. The final replay tree matched the
expected merged tree; merge-tree was clean and there was no candidate/main
changed-path overlap. The ordered source-to-replay mapping is in
`/dev/shm/ts-restack-new/replay.log`.

The first missing-object pack attempt (233,303 bytes) did not include the tip.
The follow-up explicitly imported the 72-object, 130,782-byte pack containing
the tip and closure. With `GIT_NO_LAZY_FETCH=1`, all 136 tip-minus-main object
IDs resolved locally, connectivity-only `git fsck` passed, and the independent
review confirmed durable ref/tip/tree identity. The graph and disjoint-set
source extraction checked 29 Git blobs against their recorded Git object IDs.

## Exact-source gates

Evidence summary: `/dev/shm/ts-restack-gate-new/evidence-summary.txt`. Both
Node 22.23.5 and Node 24.22.3 passed disjoint-set build and coverage (8/8,
100% lines, branches, and functions), graph build, graph tests (129/129 plus
focused coverage-parser tests 2/2), and graph coverage (129/129; 98.33% lines,
95.75% branches, 100% functions). The graph coverage scope was limited to
`algorithms.js`, `graph.js`, and `index.js`.

Freshly packed graph and disjoint-set packages installed into a scratch
consumer. Strict NodeNext ESM compilation with `skipLibCheck: false` and the
runtime consumer passed. Realpath checks confirmed graph, disjoint-set,
TypeScript, and Node type dependencies resolved from the consumer's installed
`node_modules`. The scoped coverage check passed.

## Limits

This is bounded local replay, object-integrity, build, coverage, and installed
consumer evidence. It is not a SAT/SMT proof or a global correctness proof.
No hosted CI, push, PR, merge, or publication was performed or claimed.

