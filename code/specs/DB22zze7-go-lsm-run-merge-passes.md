# DB22 — Compose bounded ordered-run merge passes

1. **Boundary.** `storage-lsm-run-merge-passes.Execute` composes the pure
   contiguous `storage-lsm-run-batch-schedule` schedule with the already
   qualified one-batch executor. It accepts the caller's `RunStore`, original
   ordered run IDs, per-batch merge limits, and aggregate executor limits. It
   has no ambient filesystem, namespace, engine, MANIFEST, or publication
   dependency. The caller serializes the store.

2. **Input and precedence.** Original IDs must be nonzero, unique, and at or
   below the Store's pre-operation issued-attempt high-water mark. Read-only
   Store snapshots may precede copying the IDs; they are copied before any
   backend callback. This prevents a later `Store.Begin` output from aliasing a
   caller-supplied future ID. Each pass consumes adjacent groups in caller
   order. The batch merge preserves every internal key and tombstone; exact
   ties keep the earliest original source through every pass. Original run
   records, including empty physical runs, are never removed or treated as
   executor-owned cleanup targets. The batch may open and close a borrowed
   reader handle for each original run.

3. **Schedule admission.** Require fan-in from 2 through platform `MaxInt`,
   because the batch API accepts `int`; validate all aggregate limits before
   opening sources or creating output. Compute the exact total batch count,
   which is strictly below twice the input count, and refuse if it exceeds `MaxBatches`, before copying the input IDs or
   making any backend call. The batch count is also admitted against the
   Store's remaining attempt quota. The executor uses the allocation-free
   schedule directly. Empty input has no output. A singleton is returned as
   the same borrowed ID without a scan or new run. The result marks it unverified by this executor; it is not a sealed
   publication result. For two or more runs, all schedule passes run in order.

4. **Batch composition.** Execute each schedule group through
   `storage-lsm-run-batch.Execute`. A pass output is a sealed temporary run and
   is the only input to its corresponding group in the next pass. The executor
   does not accumulate entry slices. It aggregates each successful batch's
   emitted entries and verified encoded run bytes with checked arithmetic,
   enforcing `MaxEntries` and `MaxOutputBytes`. It counts each issued output
   attempt against `MaxTemporaryRuns`. Before each batch, admit both
   `MaxLiveTemporaryRuns` and `MaxLiveTemporaryBytes`, reserving the Store's
   full maximum run size. The RunStore independently enforces its own attempt,
   live-run, handle, per-run, and retained-byte limits.

5. **Temporary custody.** A `CreateCreated` output attempt becomes an owned
   exact cleanup identity; only a sealed output can feed a later pass. Once a
   later batch has sealed successfully,
   its consumed executor-owned inputs are removed by exact ID. Removal is
   never attempted for original caller IDs. On failure, clean up each known-created executor-owned output once by exact
   ID. If the batch already attempted cleanup, do not repeat it; retain its
   exact cleanup failure in the result for explicit retry. Keep unknown-create
   identities as unresolved attempts without authorizing removal. Do
   not infer ownership from an ID alone or remove an uncertain create.

6. **Publication result.** On success, return the final sealed run ID, exact
   original input IDs as the caller's retirement receipt, aggregate counts,
   and no claim of publication. The caller may retire those originals only
   after its own durable table/MANIFEST publication acknowledges them. If
   publication fails, the original inputs remain available for retry. The
   final temporary run is transferred to the caller; the executor does not
   remove it.

7. **Failure and evidence.** Return the first operation error unchanged and
   record attempted close/removal cleanup failures in deterministic order.
   Every batch's own receipt remains available. Intermediate output cleanup
   never authorizes original input deletion. Success for two or more inputs
   requires each batch's clean verified EOF and sealed output receipt. The
   singleton no-op result is explicitly unverified. RunStore.Open currently
   discards close errors after some admission failures; this slice does not
   claim evidence that the lower API cannot return. The gap is tracked in
   issue #22099. Tests compare multi-pass output against an independent stable ordering model and inject failures at
   source open/read/EOF/close, create/write/finish, and exact cleanup. The
   contract proves only the supplied in-memory and adapter histories; it does
   not qualify temporary namespace recovery, engine caps, publication, or
   cold-open cleanup.

8. **Failed run admission close evidence.** `Store.OpenWithReceipt` is an
   additive form of `Store.Open`. It returns the same reader and primary error
   result as `Open`, plus a detached receipt naming the requested ID and
   whether the backend supplied a handle and whether this call attempted to
   close it. When a close was attempted, the receipt carries its exact error,
   including nil for a successful close. The receipt never claims that a
   handle is closed after a close refusal. Backend-open errors, extent
   mismatches, and ordered-run admission failures each attempt one close for a
   nonnil acquired handle. The original operation error remains the returned
   error by identity; close evidence never replaces or wraps it. Validation
   refusals before backend access have no acquired handle or close attempt.
   Legacy `Open` keeps its existing signature and delegates to the same
   admission path without changing callback order.

   Batch execution uses this additive receipt. If a failed input admission
   reports a close refusal, the batch records one `CleanupReaderClose` event
   for that ID before attempting to close earlier readers. It does not retry
   the failed admission handle's close. The multi-pass result preserves this
   event once in the batch and flattened cleanup receipts. This evidence does
   not change reader-slot accounting, run ownership, or exact-ID removal
   authority. Store does not register the failed handle as an open reader, so
   it consumes no Store reader slot; after a close refusal, backend handle
   state is uncertain outside that logical count. The receipt grants no new
   removal authority; existing Store ownership and removal rules are unchanged.
