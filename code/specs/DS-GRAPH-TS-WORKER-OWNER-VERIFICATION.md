# TypeScript graph worker owner — bounded local verification

## Source and scope

This opt-in Node prototype starts at `origin/main`
`493759559135b6e7918a314e9dc0a46404a3f1ed`, with graph source blob
`810da2241267990c54090704c56e2d962e67faf8`, index blob
`4f1389a62de92394f2397c25d338b6eafee0d9dc`, and package manifest blob
`bf720fffe056539bce490e10b5ea40fe78aa80a9`. The separately reviewed
[DT00H](DT00H-typescript-graph-worker-owner.md) spec-first commit is
`4c35925f511992773317faf3d3bb668938d8ad5d`. The reviewed byte-exact
changelog migration is `b58a7b038955e45ca5ed69b1e73b32fbb1af8bea`;
the old monolith SHA-256 `720c7b44dbbda315fa01713cac002efa04a616cc1dfeca1c9156e5d9a099cafd`
renders from seven legacy shards and `_meta.md`. Its compiled scoped/global
doc-shard checks, strict tool TypeScript compile, and npm pack shard inventory
passed before the worker feature shard was added.

`@coding-adventures/graph/worker` exports `WorkerGraph` without editing the
ordinary `Graph<T>` or algorithms. A Node worker alone holds `Graph<string>`;
the proxy posts checked string labels and finite scalar own-data property
records and returns revisions or detached plain snapshots. Its operation
surface is add-node, add-edge, snapshot, and close. A parent Node test runner
can pass invalid worker-file flags, so the proxy explicitly starts a file
worker with empty `execArgv`. This is worker confinement by message passing,
not a shared-object lock or browser-worker implementation.

## Executed local evidence

- Node `v24.22.3` package `BUILD` passed after the local disjoint-set sibling
  install/build. The deterministic corpus generator's check passed, and the
  graph package's `test:coverage` passed **157/157** tests with 97.87% lines,
  95.19% branches, and 98.84% functions across all emitted graph sources.
  The source inventory gate now sorts final emitted `.js` filenames before
  comparing them with Node's report; otherwise sibling names
  `worker-graph.js` and `worker-graph-runner.js` produced a false mismatch.
  Exact full BUILD log SHA-256:
  `9a9dcc9f0ac0298ce250834f241d4e43ba95ce2b71542366a8cdf76c53e8d1c0`.
- Both representations passed 64 independent-model seeds ×32 actions and 256
  checked-in byte streams ×64 actions. The corpus is generated reproducibly
  by `scripts/generate-worker-graph-corpus.mjs`; its SHA-256 is
  `b800358676d82af1d53584d912dc710f4ffc570428c2091480ce2fa9bfc75a92`.
  A separate ordered structural pair-map model computes expected snapshots;
  it does not call `Graph`. Each representation also passed 64 four-call
  overlapping node-write histories and 32 mixed add-node/add-edge/snapshot
  histories. Those four logical calls originate on one proxy/main thread;
  the graph owner is a distinct worker thread. Outcomes were checked against
  a finite serial-order search with response-before-
  invocation constraints. A distinct staggered schedule and executed
  skipped-write, poisoned-snapshot, duplicate-revision, and impossible-order
  controls reject fabricated outcomes. Protocol tests exercise a real worker
  thread, invalid input/weight, inherited enumerable keys, malformed matched
  replies, worker exit, safe-integer bounds, and orderly close.
- The package-owned consumer script packs graph and disjoint-set `0.1.0`
  tarballs, installs both into an empty directory, checks `npm ls --all`,
  compiles a strict NodeNext external TypeScript call site with a compile-time
  invalid-label negative control, and runs the installed worker export. BUILD
  runs this script. The checked tarball SHA-256 values were graph
  `c15da1efa83773834c7e6bc2c8725ad6f9ca20f073696c523f7805481e7463e5`
  and disjoint-set
  `c9f5a7ac02a701c3d384959ae79276897abd34eefbd105a77dff9a7416f982ff`.
  The consumer installs pinned TypeScript `5.9.3` and `@types/node` `24.19.2`
  as test tools; the graph runtime dependency is supplied by the local
  disjoint-set tarball. This is a local install check, not registry availability.
- The new rank-80 changelog shard passed scoped/global compiled
  `doc-shard-cli --check`, with unique ranks. `sync-boundary --check` passed
  (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`),
  and `validate-corpus` reported valid 210 cases/328 files with zero
  conformance executions (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
- A disposable complete-tree commit on the corrected commit lineage,
  `c8e2767cb87cc3420ddda299adb631ea360f4e2b` (tree
  `16add8eb945be702e25b03652f55a1c8d0712a21`) held the exact 18 changed
  paths before receipt pinning. Normal validated Go1.26.1 plan with
  `-diff-base b58a7b03` (worker feature only) discovered 6,536 packages,
  marked two affected, passed orphan checks, and selected zero of 33 special
  jobs, including all optional build-tool ports and neural conformance.
  Plan JSON SHA-256
  `49711189ab1af29486427e4e002429387510a878c0c84c43bd0d0c59c9383654`;
  log SHA-256
  `b53a2b14f0a72e4a9de9ef9b6840cf26ad8fc1d68ddc26e18628db42ea4f6d8b`.
  The combined stack versus main `49375955` discovered 6,536, marked ten
  affected, and selected only `run_human_language_corpus=true` of 33 special
  jobs because the prerequisite changelog migration edits the shared
  `doc-shard-cli` source. Optional build-tool ports stayed false. Its JSON
  SHA-256 was
  `b0e551c9760ebe1e29a5d1d5a2ddf7b05d2c6dc4ee94f466620c50b10d8c462a`;
  log SHA-256
  `acf50f728f58c00dca34390761bd30b4506e568ce3da4734b3b02baeeb7376a4`.
  Both plans report selection only; no selected BUILD or special job was
  executed by `-emit-plan`. Independent source, test, gate, and security
  review passed at staged tree
  `64a60f211f8c2cd68ac9a6a9ae0e8e3bdddff5b8`. CI-S19 history/trigger
  checks, warehouse upload, and remote tree/blob verification are pending.
  The three unpushed spec, migration, and feature commits were rewritten to
  use the required `Warehouse-Parent: main@493759559135b6e7918a314e9dc0a46404a3f1ed`
  trailer. Their exact independently reviewed trees and changed blobs did not
  change; the feature commit is `29c76cca1e8df4b915dfbdbf41137bb76400c4d9`.

## Limits and release state

This evidence is finite and does not prove all worker schedules, liveness,
fairness, process isolation, browser behavior, or hardware cache effects.
The four-operation serial-order checker could be encoded in SAT, but neither
`z3` nor `cvc5` is installed here and no SAT solver ran. The executed finite
search is not a general concurrency proof. The prototype has no stable IDs
for object labels, no full Graph primitive parity, no cancellation, and no
shared-memory owner. No hosted CI, native Windows execution, PR, merge, or
public package publication is claimed.
