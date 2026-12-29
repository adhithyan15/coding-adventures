# DT00K: TypeScript worker graph adjacency reads

## Source and priority

This bounded P1 item stacks on independently verified
`warehouse/typescript-graph-worker-properties-stack@2e9f3517e8ba604b6b605b02001065c495eb34ae`.
Fresh `origin/main` is `493759559135b6e7918a314e9dc0a46404a3f1ed`
with no scoped worker-source overlap. Parent proxy, runner, and wire blobs are
`5c6679bface0f1d9d3fbee9a9d1627a14c95bbc5`,
`4952239c839aca0ecd584e794c7fd171c2a7cd35`, and
`99ded8abcbed46cbefcf40e1069bb5fb8842806c`; ordinary `Graph<T>`
blob `810da2241267990c54090704c56e2d962e67faf8` stays unchanged.
[DT00H](DT00H-typescript-graph-worker-owner.md),
[DT00I](DT00I-typescript-graph-worker-primitives.md), and
[DT00J](DT00J-typescript-graph-worker-properties.md) established the
opt-in Node worker owner, topology primitives, and finite-scalar property
operations. The sequential Graph still exposes adjacency reads that the
worker subpath cannot query without requesting a full snapshot.

## Opt-in read contract

Add these asynchronous methods to `@coding-adventures/graph/worker`:

- `neighbors(label: string): Promise<string[]>`
- `neighborsWeighted(label: string): Promise<Array<[string, number]>>`
- `degree(label: string): Promise<number>`

The caller and runner both require an exact primitive string label before
the Graph query. A missing node rejects with the ordinary `Node not found`
error and changes neither state nor revision. Reads after close/failure keep
DT00H's rejection policy; request-ID exhaustion is checked before posting.
Successful reads do not advance revision. The returned array and each weighted
entry pair are detached plain values, never a live `Set`, `Map`, Graph
iterator, or Graph reference. Editing an array or pair cannot change the
worker state or another read. The same worker message is one linearization
point, and no caller closure runs in the owner.

Preserve the sequential representation's observable iteration order:
adjacency-list neighbor insertion order versus adjacency-matrix node
registration order. Do not promise one cross-representation order when those
orders differ; compare each with a separate independent structural model.
Weighted results include present zero-weight edges. A self-loop contributes
one neighbor and degree one, matching the sequential `Set` semantics.
Deletion and re-addition follow each representation's current ordering rule;
queries after a successful write observe the new state when response-before-
invocation order requires it. Ordinary `Graph<T>` retains its wider label
domain, `ReadonlySet`/`ReadonlyMap` returns, and existing API unchanged.
Message-passing ownership does not make a shared `Graph<T>` thread safe.

## Verification and limits

- Both representations: empty/isolated nodes, zero-weight edge, self-loop,
  reverse undirected lookup, missing-node error, deletion/re-addition order,
  no-read-revision, detached arrays and weighted entry pairs. Run Node 24
  package BUILD with source-mapped coverage and a strict packed NodeNext
  graph plus disjoint-set consumer that calls all three methods. Type-level
  invalid-label and runtime boxed-label negatives check both boundaries.
- Extend the independent ordered node/structural edge-map model and checked-in
  byte replay to these reads. Include a finite two-node edge-state space,
  fixed seeded histories, and executed wrong-order, omitted-zero, and
  shallow-return negative controls. Expected neighbor order and weights come
  from the model, never the Graph methods or agreement between
  representations. Check bounded overlapping logical write/read/snapshot
  histories against finite serial orders with response-before-invocation
  constraints. An actual staggered response-before-next-invocation schedule
  must reject an in-domain stale-neighbor outcome. Logical calls may originate
  on one proxy thread; the owner runs in a distinct Node worker.
- Run scoped/global doc-shard checks, boundary and corpus checks, and normal
  validated full-tree feature-only and combined Go plans. Distinguish selected
  jobs from executed BUILDs or hosted CI, and claim no native Windows run
  without one. Apply CI-S19 exact-history/trigger/PR gates and independent
  staged-tree/remote review before warehouse upload. A bounded serial-order
  SAT encoding is feasible; record whether a solver actually ran and never
  promote finite enumeration to a proof of all schedules, liveness, or
  fairness. Package publication, stable IDs for object labels, browser
  workers, and measured CPU/cache effects remain separate work.
