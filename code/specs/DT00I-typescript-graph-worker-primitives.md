# DT00I: TypeScript worker graph primitive completion

## Source and priority

This bounded P1 item follows [DT00H](DT00H-typescript-graph-worker-owner.md)
on independently verified `warehouse/typescript-graph-worker-owner-latest-main`
at `ddef66cf59a42654b8b6f2deefcd26315f01d3da`. Fresh `origin/main` is
`493759559135b6e7918a314e9dc0a46404a3f1ed`, with no overlap in this
worker owner's scoped source. The owner proxy, runner, and wire blobs are
`3b3da65569191641e5a9dbce6f27dc146f316d77`,
`b3b7ff03ef2b1e7e0f547e64307fc3663ed2a973`, and
`384b4e33ad5f0645260e2cb4c32e8b42b244bb8b`; ordinary `Graph<T>` is
`810da2241267990c54090704c56e2d962e67faf8`. The existing owner can add
nodes and edges and return snapshots, but lacks deletion and basic queries.
This item closes that bounded primitive gap before property operations or
performance measurement. The Rust weight profile and Go edge parity are
independent graph lanes; their source and verification status stay separate.

## Contract

Keep the opt-in `@coding-adventures/graph/worker` export and the existing
`Graph<T>` API unchanged. On the existing `WorkerGraph` handle add:

- `removeNode(label: string): Promise<number>` and
  `removeEdge(left: string, right: string): Promise<number>`;
- `hasNode(label: string): Promise<boolean>`,
  `hasEdge(left: string, right: string): Promise<boolean>`, and
  `edgeWeight(left: string, right: string): Promise<number>`.

Exact primitive strings remain the only labels. Validate all caller inputs
before posting, and validate the wire request again in the worker. Processing
stays on the sole owner worker and each response correlates by request ID;
there is no live `Graph` reference or caller callback in the worker. Queries
are read only and do not advance the revision. A successful deletion returns
the next safe integer revision, even when it leaves an empty graph. A failed
deletion or weight query rejects with the corresponding ordinary `Graph`
error and does not advance the revision or alter state. `hasNode` and
`hasEdge` return false for absent labels/endpoints. `edgeWeight` returns zero
for a present zero-weight edge, and rejects for absent edges. `removeNode`
removes all incident edges, including a self-loop; subsequent re-addition
follows ordinary node registration order. `removeEdge` treats endpoints as
the same undirected edge in either order. Missing-node and missing-edge error
messages are inherited from `Graph`, with pre-posting label validation taking
precedence for invalid caller values. If the revision counter is exhausted,
the pre-mutation safe-integer guard rejects even a missing deletion target;
this precedence is source-order inspection plus a helper boundary test, not an
executed 2^53-operation worker run. A closed or failed owner retains DT00H's
Promise lifecycle and rejects new requests.

The existing ordered detached snapshot remains the comparison point. A
successful read is linearized at its one worker message; concurrent logical
calls may complete in worker order. Queries must not reconstruct state from a
possibly stale snapshot. Preserve the request-ID and revision safe-integer
bounds. Property bags on unaffected nodes and edges remain attached according
to ordinary `Graph` behavior; full property mutation/query parity remains a
separate item. This protocol is Node message passing, not shared-object
multithread safety or a browser worker contract.

## Verification and release bounds

- Unit checks exercise both adjacency representations, missing and invalid
  labels, duplicate/reversed edge operations, deletion with self-loop and
  zero-weight edges, incident-edge cleanup, deletion/re-add registration
  order, unchanged properties of survivors, query values, and revision only
  on successful mutation. Execute a skipped-delete and false-query negative
  control against the independent checker.
- Extend an independent ordered node/structural edge-map model and checked-in
  byte replay corpus to include every new primitive. Expected results must
  come from that model, never `Graph` or mutual representation parity. Use
  fixed seeds, explicit corpus hash, replay IDs, and finite small-state
  enumeration where practical. Check four overlapping logical calls with
  mixed write/read/snapshot histories against a finite serial-order search
  respecting response-before-invocation; include a staggered precedence
  history and an impossible outcome control. The owner is an actual distinct
  Node worker, but the four calls may originate on one proxy/main thread.
- Run Node 24 package BUILD with scoped source coverage, the deterministic
  corpus check, and a strict external NodeNext consumer using packed graph
  and disjoint-set tarballs. Check the new methods through the installed
  package, including a compile-time invalid-label control. Run doc-shard,
  boundary, corpus, and normal validated full-tree Go plan gates on exact
  source. Distinguish selected jobs from BUILD executions and state whether
  native Windows ran. Apply CI-S19 exact-history/trigger/PR gates and
  independent exact-tree/source/remote review before a warehouse push.
- A finite serial-order search or bounded SAT encoding can check these small
  histories; record whether an actual SAT solver ran. Neither finite replay
  nor an installation test proves all schedules, liveness, or public package
  availability. Keep full graph algorithm parity, object-label stable IDs,
  browser workers, cancellation, and cache/throughput claims out of scope.
