# DT00H: TypeScript graph worker owner prototype

## Source and purpose

The source baseline is `origin/main` at
`493759559135b6e7918a314e9dc0a46404a3f1ed`: TypeScript graph
`src/graph.ts` blob `810da2241267990c54090704c56e2d962e67faf8`,
`src/index.ts` blob `4f1389a62de92394f2397c25d338b6eafee0d9dc`,
and `package.json` blob `bf720fffe056539bce490e10b5ea40fe78aa80a9`.
The ordinary `Graph<T>` uses `Map<T, ...>` identity and remains unchanged.
An object label can acquire a different identity after structured cloning,
so an opt-in worker boundary must specify its label and value domain.

This item adds a **Node.js message-passing prototype**. A dedicated worker
owns one `Graph<string>`; callers hold an asynchronous proxy, never its live
graph. Message processing is serialized by the worker event loop. This is
worker confinement, not shared-object multithread safety, lock freedom, or
fairness. Browser workers and arbitrary `Graph<T>` object labels are outside
this prototype.

## Public prototype contract

Export a named `WorkerGraph` (or equivalently named factory and handle) from
the graph package without changing `Graph<T>` or the existing algorithms.
Construction chooses `GraphRepr.ADJACENCY_LIST` or
`GraphRepr.ADJACENCY_MATRIX` and starts one Node worker. The bounded primitive
surface is:

- `addNode(label: string, properties?: GraphPropertyBag): Promise<number>`;
- `addEdge(left: string, right: string, weight?: number,
  properties?: GraphPropertyBag): Promise<number>`;
- `snapshot(): Promise<WorkerGraphSnapshot>`;
- `close(): Promise<void>`.

Each successful mutation resolves to a monotonically increasing revision.
The snapshot is a plain record with `revision: number`, `repr: GraphRepr`,
`graphProperties: GraphPropertyBag`, `nodes: Array<{label: string,
properties: GraphPropertyBag}>`, and `edges: Array<{left: string, right:
string, weight: number, properties: GraphPropertyBag}>`. Edge and node order
follows current `Graph` registration and
`edges()` behavior. Snapshot records are plain structured-clone values,
detached from worker state and from later snapshots. A caller may mutate a
returned record without changing the owner. A self-loop and zero-weight edge
remain representable; `addEdge` may create its endpoints as current `Graph`
does. A rejected non-finite or negative weight creates no endpoint.

Only exact primitive strings are accepted as labels at runtime; boxed strings,
objects, symbols, and other values are rejected before posting a message.
Property bags have exactly `Object.prototype` or `null` as their prototype.
Every own key must be a string-keyed, enumerable data descriptor with an exact
`string | finite number | boolean | null` value. Ordinary `{}` is accepted;
reject own accessors or symbols, enumerable inherited keys, unsafe keys
(`__proto__`, `constructor`, `prototype`), non-finite values, and unsupported
or cyclic values before posting. Copy accepted bags at ingress
so mutation of a caller-owned bag after invocation cannot change the queued
request. Validate again inside the worker before invoking `Graph` so malformed
wire messages cannot broaden this domain. These restrictions are narrower
than ordinary `Graph<T>` and do not silently alter its API.

A normal request has a private monotonically increasing integer ID from 1
through `Number.MAX_SAFE_INTEGER`; reject exhaustion before posting. The
orderly-close control uses reserved ID 0 so exhaustion cannot prevent cleanup.
The worker rejects a mutation before touching `Graph` if the next revision
would exceed `Number.MAX_SAFE_INTEGER`. Response correlation
must not depend on completion order. Each method's Promise settles exactly
once. Known validation or graph errors reject that request without killing
the worker. On worker error or unexpected exit, all pending requests reject;
new requests reject after close or failure. `close()` marks the handle closed,
lets already posted requests settle, requests orderly shutdown, and releases
the worker; repeated close, including after worker failure, resolves
idempotently after cleanup. Calls started after close begins
reject. A worker crash may lose in-flight work, so no persistence claim is
made. No caller callback executes in the worker or under a lock.

## Verification and limits

First shard the graph package's monolithic `CHANGELOG.md` byte-exactly with
`doc-shard-cli` in a separate commit. Add a new ranked feature shard; do not
commit the rendered aggregate. Verify both graph representations.

- Unit cases cover domain rejection, default and zero weights, self-loops,
  property copying, revision/order, closed/failed lifecycle, malformed wire
  input, worker error propagation, and detached snapshots. Assert a worker
  thread ID differs from the test's main thread in a package-local probe.
- An independent ordered string-node and structural edge-map model drives
  fixed-seed histories and a checked-in replayable byte corpus. It does not
  call `Graph` to calculate expected snapshots. Exercise four overlapping
  logical callers, record invocation and response order, and search finite
  serial orders respecting real-time precedence. Execute a skipped-write and
  snapshot-alias negative control that the checker must reject. This is
  bounded evidence, not a proof of every scheduling interleaving.
- Run the Node 24 package BUILD/coverage gate, a strict NodeNext external
  consumer of packed graph and required disjoint-set artifacts, and the
  repository boundary/corpus checks. Run the normal validated full-tree Go
  build-tool plan on the exact staged diff and distinguish selected jobs from
  executed BUILDs. Apply CI-S19 history/trigger/PR gates before warehouse
  upload. No native Windows or browser-worker claim follows from Linux gates.
- A finite SAT encoding of serial order is possible; report whether a solver
  was actually run. If absent, retain the independent exhaustive small-history
  search and do not call it a proof of general concurrency correctness.

Full `Graph<T>` primitive parity, stable IDs for object labels, shared-memory
owners, browser-worker packaging, cancellation, and throughput/cache measures
remain separately prioritized work.
