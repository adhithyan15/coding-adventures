# DB22 — Compose bounded ordered-run merge passes

1. **Boundary.** `storage-lsm-run-merge-passes.Execute` composes the pure
   contiguous `storage-lsm-run-batch-schedule` schedule with the already
   qualified one-batch executor. It accepts the caller's `RunStore`, original
   ordered run IDs, per-batch merge limits, and aggregate executor limits. It
   has no ambient filesystem, namespace, engine, MANIFEST, or publication
   dependency. The caller serializes the store.

2. **Input and precedence.** Original IDs are copied before any callback,
   must be nonzero and unique, and remain in caller order. Each pass consumes
   adjacent groups in that order. The batch merge preserves every internal key
   and tombstone; exact ties keep the earliest original source through every
   pass. Original runs, including empty physical runs, are never removed,
   closed by the executor, or treated as executor-owned cleanup targets.

3. **Schedule admission.** Validate fan-in and all aggregate limits before
   opening sources or creating output. Compute the exact total batch count with
   checked arithmetic and refuse if it exceeds `MaxBatches`, before allocating
   a proportional batch plan or calling the store. The executor uses the
   allocation-free schedule directly. Empty input has no output. A singleton
   is already the final run and is returned unchanged; no scan or new run is
   needed. For two or more runs, all schedule passes run in order.

4. **Batch composition.** Execute each schedule group through
   `storage-lsm-run-batch.Execute`. A pass output is a sealed temporary run and
   is the only input to its corresponding group in the next pass. The executor
   does not accumulate entry slices. It aggregates each successful batch's
   emitted entries and verified encoded run bytes with checked arithmetic,
   enforcing `MaxEntries` and `MaxOutputBytes`. It counts each issued output
   attempt against `MaxTemporaryRuns`; the RunStore independently enforces its
   own attempt, live-run, handle, per-run, and retained-byte limits.

5. **Temporary custody.** Only IDs returned by a sealed batch output become
   executor-owned temporary runs. Once a later batch has sealed successfully,
   its consumed executor-owned inputs are removed by exact ID. Removal is
   never attempted for original caller IDs. On failure, clean up each known-
   created executor-owned output once by exact ID, retaining unknown-creation
   identities and every cleanup refusal in the result for explicit retry. Do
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
   never authorizes original input deletion. Success requires each batch's
   clean verified EOF and sealed output receipt. Tests compare multi-pass
   output against an independent stable ordering model and inject failures at
   source open/read/EOF/close, create/write/finish, and exact cleanup. The
   contract proves only the supplied in-memory and adapter histories; it does
   not qualify temporary namespace recovery, engine caps, publication, or
   cold-open cleanup.
