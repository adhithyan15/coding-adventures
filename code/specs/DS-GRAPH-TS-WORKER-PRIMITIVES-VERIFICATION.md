# TypeScript WorkerGraph primitives — bounded local verification

## Source and scope

This item builds on independently verified
`warehouse/typescript-graph-worker-owner-latest-main@ddef66cf59a42654b8b6f2deefcd26315f01d3da`
and reviewed spec-first [DT00I](DT00I-typescript-graph-worker-primitives.md)
commit `c7ed48aae4b351fec6ebfccffb5cac61fdd53b6d`. Fresh `origin/main`
is `493759559135b6e7918a314e9dc0a46404a3f1ed`; the worker proxy,
runner, and wire source blobs at the parent are `3b3da655`, `b3b7ff03`,
and `384b4e33`. Ordinary `Graph<T>` remains blob `810da224` and is not
modified. The opt-in Node worker subpath adds remove-node/remove-edge and
has-node/has-edge/edge-weight. Reads do not advance revision; only successful
deletions do. Worker confinement by message passing does not make a shared
`Graph` object safe across threads.

## Executed local evidence

- Node `v24.22.3` package `bash -e BUILD` passed 167/167 tests, scoped
  source-mapped coverage 98.03% lines / 95.58% branches / 98.90% functions,
  deterministic corpus check, and strict packed NodeNext external consumer.
  Full BUILD log SHA-256:
  `788971c9d7132a32895e27a694bc52fde72594d74276b5da4b50d7b8a3cd96c4`.
  Installed graph and disjoint-set `0.1.0` tarball SHA-256 values were
  `a63714355e8f44b5af120c9fb16403b3a06be72decf050d08574607e6942e33c`
  and `c9f5a7ac02a701c3d384959ae79276897abd34eefbd105a77dff9a7416f982ff`.
  `npm ls --all` was clean and strict installed declarations rejected an
  object-label call at compile time. This checks local closure, not a public
  registry release.
- Both representations passed 64 fixed-seed ×32-action histories and 256
  checked-in 64-byte histories, now decoding all five new primitives. The
  corpus SHA-256 is
  `b800358676d82af1d53584d912dc710f4ffc570428c2091480ce2fa9bfc75a92`.
  All 27 two-node states formed by absent/zero/two-weight choices for the
  `A-A`, `A-B`, and `B-B` edge slots were also checked per representation,
  including node deletion after each state.
  Expected topology, registration order, weight, properties, and revision
  come from an independent ordered node/nested edge-map model, not the Graph
  implementation or representation parity. Direct tests cover zero-weight
  reverse edges, a self-loop, incident-edge deletion, preserved surviving
  properties, missing errors, and matrix/list deletion then re-add order.
- Each representation passed 32 four-call mixed remove/read/add/snapshot
  histories searched against finite serial orders with real-time precedence.
  A distinct actual response-before-next-invocation removal/read/snapshot
  schedule rejects in-domain stale-edge snapshot and wrong boolean-read
  outcomes; an overlapping revision mutant also fails. Four logical calls
  originate on one proxy/main thread; the mutable owner is a distinct Node
  worker. Source inspection and `nextSafeInteger(MAX_SAFE_INTEGER)` helper
  test establish the pre-delete revision guard order; reaching that boundary
  through 2^53 worker mutations was not executed.
- The rank-90 graph changelog shard passed scoped and global compiled
  `doc-shard-cli --check`. `sync-boundary --check` passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`).
  `validate-corpus` passed 210 cases/328 files with zero conformance runs
  (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
  Normal validated Go1.26.1 plans ran on disposable full-tree commit
  `6ba162c56bdb4fde87a533a14aeba89b0d54de84` at tree
  `fcc7cdc50d249f7541faf22d323a19340c73a2b5`, with the exact 11 scoped
  paths before the final receipt pin. Feature-only `-diff-base c7ed48aa`
  discovered 6,536 packages/2 affected, passed orphan validation, and
  selected zero of 33 special jobs, including optional build-tool and neural
  conformance (plan JSON SHA-256
  `7fb304e491a42345abf890ebd93915bbee68d18c69b12041621fab365db7ed70`,
  log SHA-256
  `7d8842c9539eb42742d5f7a707fe32d50a3c512d38c2148971b29e79525c6601`).
  Combined versus main `49375955` discovered 6,536/10 affected and selected
  only `run_human_language_corpus=true` among 33 special jobs because the
  parent changelog migration edits shared `doc-shard-cli` source; optional
  build-tool ports stayed false (plan JSON SHA-256
  `b0e551c9760ebe1e29a5d1d5a2ddf7b05d2c6dc4ee94f466620c50b10d8c462a`,
  log SHA-256
  `5977ea27da7a4127e9e8d7c4ab18f7fc7b31dd1c9a541bb686e60b8bfd7be01e`).
  An initial plan on a shallow clone fell back to all-package hash selection;
  it was discarded, then the clone was unshallowed before these two normal
  plans. Plans report selected jobs, not executed BUILDs or hosted CI.
  Independent final source, model, gate, and changed-content security review
  passed at staged tree `aafe18e7fd51b1d78c31574bed7e4ee9ecc460cf`.
  CI-S19 history/trigger checks, warehouse upload, and remote tree/blob
  verification remain pending.

## Limits and release state

These finite histories do not prove all schedules, liveness, fairness, or
process durability. A bounded serial-order SAT encoding is feasible, but no
SAT run is claimed. No native Windows BUILD, hosted CI, PR, merge, or public
publication is claimed. Property mutation/query parity, object-label stable
IDs, browser workers, cancellation, and measured CPU/cache effects remain
separate work.
