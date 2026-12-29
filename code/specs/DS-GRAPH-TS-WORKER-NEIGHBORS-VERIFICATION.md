# TypeScript WorkerGraph adjacency reads — bounded local verification

## Source and scope

This item stacks on independently verified
`warehouse/typescript-graph-worker-properties-stack@2e9f3517e8ba604b6b605b02001065c495eb34ae`
and reviewed spec-first [DT00K](DT00K-typescript-graph-worker-neighbor-reads.md)
commit `f1cb7fcf39e6ddd08092f5624a5c3578231424b3`. Fresh `origin/main`
was `493759559135b6e7918a314e9dc0a46404a3f1ed` at selection, with no
scoped worker-source overlap. The parent proxy, runner, and wire blobs were
`5c6679bf`, `4952239c`, and `99ded8ab`; ordinary `Graph<T>` remains blob
`810da224` and is unchanged. Three opt-in adjacency reads extend only the
Node worker message-passing subpath.

## Executed local evidence

- Node `v24.22.3` graph `bash -e BUILD` passed 185/185 tests, scoped
  source-mapped coverage 97.73% lines / 95.21% branches / 99.05% functions,
  checked-in worker corpus check, and a strict packed NodeNext consumer that
  calls all three reads. BUILD log SHA-256:
  `f8c5ccc0b809850bd94bb9bde5a0871927d0af3c8d3fd73fb64969344e28435e`.
  Installed graph and disjoint-set `0.1.0` tarballs had SHA-256 values
  `50d84899f367445ff7430f638014b1f58b401846087662f94af69e635b0a04b4`
  and `c9f5a7ac02a701c3d384959ae79276897abd34eefbd105a77dff9a7416f982ff`.
  `npm ls --all` was clean. Installed declarations reject an object-label
  adjacency-read call at compile time; proxy and runner also reject boxed
  labels at runtime. This tests local tarball closure, not a public release.
- Both representations passed 64 fixed-seed ×32-action independent model
  histories and 256 checked-in 64-byte replay histories now including all
  three adjacency reads. Corpus SHA-256:
  `b800358676d82af1d53584d912dc710f4ffc570428c2091480ce2fa9bfc75a92`.
  Each representation also passed all 27 two-node edge states from absent,
  zero, and two-weight choices for self-loop/cross-edge slots, checking
  adjacency before and after node deletion. The independent model stores
  ordered nodes, structural edge pairs, and separate per-node adjacency
  insertion order; matrix expectations filter node registration order.
  Neither Graph methods nor agreement between representations supply
  expected results. Direct tests distinguish the list's `C,B` from the
  matrix's `B,C` for the same graph, verify zero-weight presence/self-loop
  degree one/deletion and re-add order, and mutate returned arrays and entry
  pairs to catch a shallow-return implementation.
- Each representation passed 32 four-call mixed remove/add/weighted-read/
  snapshot histories against finite serial orders with response-before-
  invocation constraints. Actual staggered response-before-next-invocation
  schedules reject in-domain stale-neighbor and omitted-zero outcomes.
  Four logical calls originate on one proxy/main thread; the owner is a
  distinct Node worker.
- The rank-110 graph changelog shard passed scoped compiled
  and global `doc-shard-cli --check`. `sync-boundary --check` passed (log
  SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`).
  `validate-corpus` passed 210 cases/328 files with zero conformance runs
  (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
  Normal validated Go1.26.1 plans ran on disposable full-tree commit
  `79e80784e97d1bbdc0355745f2047914b4a1ec1c` at tree
  `5e712f30abbf7e291f1a81a99bf9bd9d1637a02c`, with the exact ten
  scoped paths before this receipt-only plan pin. Feature-only
  `-diff-base f1cb7fcf` discovered 6,536 packages/2 affected, passed orphan
  validation, and selected zero of 33 special jobs, including optional
  build-tool and neural conformance (plan JSON SHA-256
  `ab38e830070686350246483d15e07cebe7ed7242929277e92acbe05440bcb60d`,
  log SHA-256
  `ff4937f2182e4890a404f28bb84a739f4d3d914fa9c421d2ebdcd83d1b6ed92d`).
  Combined versus main `49375955` discovered 6,536/10 affected and selected
  only `human-language-corpus=true` among 33 special jobs because the parent
  changelog migration edits shared `doc-shard-cli` source; optional
  build-tool ports stayed false (plan JSON SHA-256
  `b0e551c9760ebe1e29a5d1d5a2ddf7b05d2c6dc4ee94f466620c50b10d8c462a`,
  log SHA-256
  `e654ea6b6ce01ad5af3793eb438317f1da4174528d07b1bb9ff20731b367c4a0`).
  Plans report selected jobs, not executed BUILDs or hosted CI.
  Independent source, model, gate, and changed-content security review passed
  at staged tree `d89d8371d6ea95710c4081679b0e46a33227d9c8`.
  CI-S19 history/trigger gates, warehouse upload, and remote tree/blob
  verification remain pending.

## Limits and release state

These finite histories do not prove all schedules, liveness, fairness, or
process durability. A bounded serial-order SAT encoding is feasible; no SAT
solver was run. Message passing does not make a shared `Graph<T>` thread safe.
No native Windows BUILD, hosted CI, PR, merge, or public publication is
claimed. Stable IDs for object labels, browser workers, and measured CPU/cache
effects remain separate work.
