# TypeScript WorkerGraph properties — bounded local verification

## Source and scope

This item stacks on independently verified
`warehouse/typescript-graph-worker-primitives-stack@c2ca28ff4a1aa2db5cd9e3fafcc8bcc1c001c87d`
and reviewed spec-first [DT00J](DT00J-typescript-graph-worker-properties.md)
commit `6a637a8acd05b2696c1a884846e276587652ba1c`. Fresh `origin/main`
was `493759559135b6e7918a314e9dc0a46404a3f1ed` at selection; its
worker-source paths do not overlap this stack. The parent proxy, runner, and
wire blobs were `b6a18d70`, `6a63d84a`, and `d8236f25`; ordinary `Graph<T>`
remains blob `810da224` and is unchanged. Nine opt-in graph/node/edge
property methods extend only the Node worker message-passing subpath.

## Executed local evidence

- Node `v24.22.3` graph `bash -e BUILD` passed 178/178 tests, scoped
  source-mapped coverage 97.66% lines / 95.12% branches / 99.02% functions,
  checked-in worker corpus check, and a strict packed NodeNext consumer that
  calls all nine methods. BUILD log SHA-256:
  `9f0f7f8a33ad6eace6f3a3974d972f3bccffd235e49a968512cd4c8539311eb0`.
  Installed graph and disjoint-set `0.1.0` tarballs had SHA-256 values
  `f096cd7907192e919acee1bae85b088efb2911cbda406ac5bdd98ed7a612cbac`
  and `c9f5a7ac02a701c3d384959ae79276897abd34eefbd105a77dff9a7416f982ff`.
  `npm ls --all` was clean. The installed declarations reject an object
  property value in a compile-time negative. This is a local file-tarball
  dependency closure, not a public release.
- Both representations passed 64 fixed-seed ×32-action model histories and
  256 checked-in 64-byte replay histories, now including property operations.
  Corpus SHA-256:
  `b800358676d82af1d53584d912dc710f4ffc570428c2091480ce2fa9bfc75a92`.
  Each representation also passed 36 finite graph/node/edge property states
  across scalar values, canonical weights, and property tags. Expected
  revision, property bags, topology, and registration order came from an
  independent ordered node/nested edge-map model, not Graph or parity between
  representations. Direct tests exercise detached bags, reverse edge weight
  set/reset-to-one, accepted no-op removals, unsafe keys, nonfinite/negative
  values, missing errors, and malformed wire requests. Caller mutation of a
  returned bag is an executed shallow-return negative control; fabricated
  skipped-write and bad-weight-reset snapshots differ from model expectations.
- Each representation passed 32 four-call mixed property write/read/snapshot
  histories searched against finite serial orders with response-before-
  invocation constraints. An actual staggered write→read→snapshot sequence
  rejects an in-domain skipped-property-write outcome. Four logical calls
  originate on one proxy/main thread; the owner is a distinct Node worker.
- The rank-100 graph changelog shard passed scoped and global compiled
  `doc-shard-cli --check`. `sync-boundary --check` passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`).
  `validate-corpus` passed 210 cases/328 files with zero conformance runs
  (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
  Normal validated Go1.26.1 plans ran on disposable full-tree commit
  `79a10f410ff60eae7e84c2fb0d85b3ea9c2a5682` at tree
  `8d164befc8cd1c1bb8f9a423f5483787e013b512`, with the exact ten
  scoped paths before this receipt-only plan pin. Feature-only
  `-diff-base 6a637a8a` discovered 6,536 packages/2 affected, passed orphan
  validation, and selected zero of 33 special jobs, including optional
  build-tool and neural conformance (plan JSON SHA-256
  `a9e36edc19c94e9ae9a7c10b752f6fd76a5495cfd1994fa908a6604a1d14f65c`,
  log SHA-256
  `c0aa7ab267a4f0e5344b9bd69aed4715e1aae3a5bd91f3453b237eb94253e1f7`).
  Combined versus main `49375955` discovered 6,536/10 affected and selected
  only `human-language-corpus=true` among 33 special jobs because the parent
  changelog migration edits shared `doc-shard-cli` source; optional
  build-tool ports stayed false (plan JSON SHA-256
  `b0e551c9760ebe1e29a5d1d5a2ddf7b05d2c6dc4ee94f466620c50b10d8c462a`,
  log SHA-256
  `c10f989f2dff1de5396296c69cc37c9c428e8093caf6e7f023268a66fafd0a6c`).
  Plans report selected jobs, not executed BUILDs or hosted CI.
  Independent source, model, gate, and changed-content security review passed
  at staged tree `531c6a309ac818891b8aeed80c3fc94e2919a565`.
  CI-S19 history/trigger gates, warehouse upload, and remote tree/blob
  verification remain pending.

## Limits and release state

These finite histories do not prove all schedules, liveness, fairness, or
process durability. A bounded serial-order SAT encoding is feasible; no SAT
solver was run. Message passing does not make a shared `Graph<T>` thread safe.
No native Windows BUILD, hosted CI, PR, merge, or public publication is
claimed. Neighbor/degree parity, stable IDs for object labels, browser workers,
and measured CPU/cache effects remain separate work.
