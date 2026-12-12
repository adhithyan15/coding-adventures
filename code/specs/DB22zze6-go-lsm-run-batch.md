# DB22 — One bounded ordered-run batch

1. **Boundary.** `storage-lsm-run-batch.Execute(store, inputIDs, limits)` executes
   exactly one caller-ordered contiguous group from the immutable run schedule.
   It does not choose groups, repeat passes, retire inputs, publish SSTs, or
   update database metadata. The caller serializes the RunStore and retains
   custody of every input ID.

2. **Admission.** Before RunStore callbacks, require a nonnil store, positive
   fan-in, a nonempty input slice within fan-in, and nonzero unique IDs. Copy the
   ordered ID slice. Preserve caller order because it defines stable tie
   precedence. One input is valid. An empty source run still produces a new
   sealed empty run. An empty input slice is invalid.

3. **Bounded source phase.** Open inputs in caller order. On refusal, ask still
   open readers to close in that same order. A reader that reached verified EOF
   may already have closed during cursor advancement. Prime the lower pull merge
   cursor before output creation. Retain at most one head per source under the
   explicit `MaxRetainedHeadBytes` budget, plus one detached output entry and
   the RunStore writer's bounded codec state. The temporary ordered run store
   independently bounds attempts, active handles, file bytes, and retained
   space. Do not build an entry slice proportional to input size.

4. **Stable merge semantics.** Inputs are strict increasing internal-key
   streams. Use `storage-lsm-entry-source-merge` directly over the readers. Emit
   every distinct internal key, version, and tombstone. Exact ties retain the
   earliest input stream's complete entry. The merge cursor advances an entire
   tie cohort before emission, so any tied-source error withholds that key and
   preserves only the already emitted prefix.

5. **Output commit gate.** Begin the fresh output only after all readers open
   and cursor priming succeeds. Append each detached merged entry in cursor
   order. Success requires cursor clean EOF and successful `RunReader.Verified()`
   for every input, followed by `Finish()` reporting a sealed receipt. Do not
   call `Finish` after an input or append error because that would turn a prefix
   into a valid temporary run. Call `Writer.Abort()` exactly once on a failure
   before `Finish`. Abort closes without writing a footer. If `Finish` itself
   fails, it has already closed the writer and cleanup proceeds directly to
   authorized exact-ID removal.

6. **Create custody and cleanup.** Preserve the first operation error
   unchanged. A Begin refusal with `Attempt.ID == 0` is reported as
   `PhaseBeginRefused`. This distinguishes refusal before an output ID was
   issued from a `CreateNoEffect` or `CreateUnknown` attempt that consumed one.
   A `CreateCreated` output ID is known-owned. After Abort or failed Finish,
   attempt exact-ID `Remove` once. A `CreateNoEffect` attempt consumes its ID
   but authorizes no unlink. `CreateUnknown` also authorizes no unlink, even
   when an uncertain entry may exist. Record source close, writer close, and
   removal failures in deterministic operation order in the receipt. They do
   not replace the operation error. A failed removal leaves its exact output
   ID and cleanup evidence available for a caller retry. Never remove inputs.

7. **Validation assumptions and gates.** Finite local and independent
   observations validate these assumptions for the exercised profiles. They do
   not prove them for every backend. The batch relies on RunStore for sealed
   input admission, stable extents, verified EOF receipts, monotonic attempt
   IDs, and classified create outcomes. It relies on the merge cursor for key
   validation, stable ties, and bounded heads. Maintained tests cover invalid
   preflight with zero effects, stable multi-run values and tombstones with
   earliest duplicate precedence, an empty singleton, late frame/footer/close
   failures after a prefix, partial output writes and Finish errors,
   Created/NoEffect/Unknown cleanup, failed removal and retry, input
   preservation, and receipt/cleanup ordering.
