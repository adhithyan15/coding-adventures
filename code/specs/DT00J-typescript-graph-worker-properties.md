# DT00J: TypeScript worker graph property parity

## Source and priority

This bounded P1 item stacks on independently verified
`warehouse/typescript-graph-worker-primitives-stack@c2ca28ff4a1aa2db5cd9e3fafcc8bcc1c001c87d`.
Fresh `origin/main` is `493759559135b6e7918a314e9dc0a46404a3f1ed`
with no scoped worker-source overlap. The proxy, runner, and wire blobs at
the parent are `b6a18d7056ffa72c50a6aab24528965e6c9b9f00`,
`6a63d84abebf7fc0069d852d6e1b7484f887b319`, and
`d8236f255594ad1a1ed9cffb3ac2869839d7c6bf`; ordinary `Graph<T>` is
`810da2241267990c54090704c56e2d962e67faf8` and stays unchanged.
[DT00H](DT00H-typescript-graph-worker-owner.md) established worker
confinement, and [DT00I](DT00I-typescript-graph-worker-primitives.md)
completed topology deletion/queries. Graph, node, and edge property operations
are the next bounded parity gap before neighbor/degree queries, arbitrary
object-label identity, browser workers, or measurements.

## Opt-in worker contract

Retain the `@coding-adventures/graph/worker` export and `WorkerGraph` handle.
Add these asynchronous methods with the same string-label restriction:

- `graphProperties(): Promise<GraphPropertyBag>`;
  `setGraphProperty(key: string, value: GraphPropertyValue): Promise<number>`;
  `removeGraphProperty(key: string): Promise<number>`;
- `nodeProperties(label: string): Promise<GraphPropertyBag>`;
  `setNodeProperty(label: string, key: string, value: GraphPropertyValue): Promise<number>`;
  `removeNodeProperty(label: string, key: string): Promise<number>`;
- `edgeProperties(left: string, right: string): Promise<GraphPropertyBag>`;
  `setEdgeProperty(left: string, right: string, key: string,
  value: GraphPropertyValue): Promise<number>`;
  `removeEdgeProperty(left: string, right: string, key: string): Promise<number>`.

The caller and runner both accept only exact primitive string keys. Reject
`__proto__`, `constructor`, and `prototype` so neither ordinary Object-backed
bags nor serialization can treat a property as an object-control field.
Property values are exact primitive strings, finite numbers, booleans, or
`null`; reject boxed, object, undefined, symbol, bigint, and non-finite
values before posting. For `setEdgeProperty(..., "weight", value)`, require
a finite nonnegative number before posting and let ordinary `Graph` apply
the canonical weight update to both storage and property view. Removing an
edge's `weight` property resets its weight to `1` and retains canonical
`weight: 1` in `edgeProperties()` and snapshots, as ordinary `Graph` does.
Zero-weight edges remain present. For other keys, preserve the existing bag
merge/remove semantics. Validation of labels, then key, then value happens
before posting; on valid wire input, ordinary `Graph` missing-node/missing-
edge errors are propagated without revision or state change. A missing
graph-property key is a successful no-op removal. Removing a missing key on
an existing node or edge is also successful; these accepted writes advance
revision even if no visible field changes. Calls after close/failure retain
DT00H's Promise rejection behavior.

One worker message remains one linearization point. Read operations do not
advance revision and return detached plain records, so editing a returned
bag cannot change worker state or a later snapshot. Successful set/remove
operations advance revision by one after the underlying `Graph` operation
returns. A rejected operation leaves revision and topology/property bags
unchanged. The next-safe-integer guard runs before any mutation; exhaustion
precedes even an otherwise missing-key/endpoint error, consistent with DT00I.
No caller callback executes inside the worker. Ordinary `Graph<T>` still
supports its existing wider value API and is not silently restricted.
Message passing does not make a shared `Graph` object thread safe.

## Verification and limits

- Both representations: graph/node/edge bag get/set/remove, reverse edge
  lookup, missing endpoint errors, unsafe/invalid keys and values, detached
  returned bags and snapshots, zero/self-loop edges, canonical weight set
  and remove-to-one, no-op remove revision, and validation precedence. Run
  Node 24 package BUILD with source-mapped coverage and a strict NodeNext
  consumer of packed graph and disjoint-set tarballs that calls every new
  method and checks an invalid-value TypeScript negative where types can
  express it. Runtime tests cover restrictions TypeScript cannot express.
- Extend the independent ordered node/structural edge-map model and
  checked-in byte replay to property operations, with fixed seeds and
  reproducible corpus hash. Include a finite small-key/value state space
  and executed shallow-return, skipped-property-write, and incorrect-weight-
  reset mutants. Expected values come from this model, never Graph or
  agreement between representations. Check bounded overlapping logical
  write/read/snapshot histories against finite serial orders with
  response-before-invocation constraints; include an in-domain impossible
  outcome. Calls may originate on one proxy thread; the owner is an actual
  different Node worker thread.
- Run scoped/global doc-shard checks, boundary and corpus gates, and normal
  validated full-tree feature-only and combined Go plans. Distinguish selected
  jobs from executed BUILD/hosted CI; no native Windows claim without a native
  run. Apply CI-S19 exact history, trigger and PR gates and independent
  exact-tree/remote review before warehouse upload. A small serial search
  could be encoded as SAT; record whether a solver actually ran and do not
  treat finite testing as a proof of all schedules, liveness, or fairness.
  Publication, cache-performance claims, neighbor/degree parity, and object
  identity beyond the string-label protocol remain separate work.
