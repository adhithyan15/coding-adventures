# DB22 — Journal bounded temporary-run intent evidence durably

1. **Boundary and lower contracts.** Add `storage-lsm-run-intent-journal`, a
   reusable Go package for typed temporary-run evidence over LevelDB logical
   log records. It owns one serialized caller-supplied append session and
   performs a strict cold scan. It does not acquire a lock, discover files,
   repair a tail, delete a run, bind a namespace token to a directory, or
   change engine limits.

   `storage-record-frame` DBRF v1 validates exactly one frame. The DBRI codec
   is a complete-transcript format, not an appendable journal. This journal
   stores one DBRI frame containing exactly one event as the payload of each
   separate LevelDB logical log record. Frames are not concatenated or
   treated as chunks. One event frame is 64 bytes: DBRF 16-byte framing,
   DBRI 16-byte header, and one 32-byte event. CRC-32C detects accidental
   corruption; it is not authentication or proof of provenance.

   The physical log-fragment header is seven bytes. A 64-byte payload can be
   a 71-byte FULL record when it fits, a two-header FIRST/LAST record near a
   boundary, or have zero through six padding bytes before a FULL record when
   fewer than seven bytes remain. With exactly seven bytes remaining, FIRST
   has zero payload and LAST follows. Derive each offset, gap, and exclusive
   end from `storage-leveldb-log-record-plan.New`; never assume a fixed stride.
   For a canonical journal that starts at offset zero and appends only 64-byte
   event payloads, the geometry has one initial transient then a 3,230-record
   cursor period. Its only reachable padding widths are zero and four; the
   first four-byte gap precedes record index 3,230. The zero-through-six and
   exact-seven boundary vectors below test the lower planner contract, not
   states reachable through this journal API.

2. **Public API and caller ownership.** The package exposes:

   ```go
   type SyncWriter interface { io.WriterAt; Sync() error }
   type Limits struct {
       MaxJournalBytes uint64; MaxReadBytes uint64
       MaxEvents uint64; MaxOperations uint64; MaxWorkUnits uint64
   }
   func OpenSession(source io.ReaderAt, writer SyncWriter, fileSize int64,
       namespaceToken uint64, limits Limits) (*Session, RecoveryReceipt, error)
   func (s *Session) BeginCreate() (Operation, AppendReceipt, error)
   func (s *Session) BeginCleanup(runID uint64) (Operation, AppendReceipt, error)
   func (s *Session) Finish(operation Operation, outcome Outcome) (AppendReceipt, error)
   func (s *Session) FinalizeUnknown(operation Operation) (AppendReceipt, error)
   func (s *Session) FinalizePendingUnknown(pending OperationIdentity) (AppendReceipt, error)
   ```

   `Outcome` and `OperationIdentity` are aliases of the existing semantic
   replay types. `RecoveryReceipt` contains detached `Observations`, an
   optional detached `Pending` tuple, ReaderAt call/byte counts, decoded
   record count, and charged work. `AppendReceipt` contains detached
   `OperationIdentity`, `LowerCallAttempted`, the exact lower append Receipt,
   optional detached Observation, per-call work, and Advanced/Poisoned flags.
   On failed OpenSession, RecoveryReceipt may contain progress counters but
   has no observations or pending tuple.

   OpenSession rejects nil and typed-nil ReaderAt/SyncWriter collaborators
   before any read or write. The caller serializes methods, supplies a stable
   ReaderAt view and writer for the same intended log, holds exclusive
   append-position access, and prevents concurrent mutation. The caller keeps
   exactly one live Session owner for that intended log; before reopening, it
   retires or discards every alias of the old Session so independent cursors
   cannot alternate appends. These are preconditions, not physical identity
   checks, and no global registry enforces them. The caller supplies a nonzero
   namespace token; the package checks equality but cannot prove freshness or
   physical binding.

   Session copies share one private state pointer containing cursor, counts,
   pending identity, poison state, retained history, and work budget; they
   cannot fork append positions. An Operation contains the exact event tuple
   plus private Session-state identity. Finish and active FinalizeUnknown
   reject handles from another Session even if tuples match. Recovery exposes
   a pending tuple only as a detached OperationIdentity; it never returns a
   resumable handle. That tuple can only be supplied to FinalizePendingUnknown
   for exact matching against the current recovered tail.

3. **Intent and result boundary.** BeginCreate assigns the next contiguous
   journal-evidence RunID and OperationID. These IDs are local to this
   journal transcript; this package has no Store binding and proves no mapping
   to a future Store ID. A later adapter must qualify that mapping, including
   refusal and recovery alignment. BeginCleanup assigns the next
   OperationID and admits only a known-created, not-acknowledged run from
   accepted history. Both append an exact Intent first. They return an
   Operation handle only when lower durable Append returns StageDurable and
   nil error. This Sync acknowledgement is the sole boundary that permits
   the caller to attempt the named external operation; the package never
   invokes it.

   Finish appends the exact matching Result. Create outcomes are Unknown,
   Created, and NoEffect. Cleanup outcomes are Unknown, Acknowledged, Refused,
   and Uncertain. FinalizeUnknown appends the existing exact FinalizeUnknown
   event with Unknown; FinalizePendingUnknown closes an exact cold-recovered
   pending tuple. Both classify create as Unknown and cleanup as Uncertain;
   neither asserts a physical result. A recovered Intent is never resumed.
   Continuing requires a durable finalizer and then a new Intent with its own
   StageDurable receipt.

   Cold scan observes complete bytes but does not prove the last event's
   earlier append returned StageDurable. Recovered results are evidence, not
   new durability receipts or host permissions. The successful
   RecoveryReceipt exposes only the semantic observations of admitted bytes;
   its counters do not say which historical appends were acknowledged. A successfully synced new
   Intent acknowledges the current prefix and new Intent under the caller's
   same-file precondition. It does not authorize an old pending operation.
   An absent result is never synthesized as NoEffect or Acknowledged.

4. **Receipts and state transitions.** AppendReceipt reports event identity,
   `LowerCallAttempted`, the exact lower durable-append Receipt, per-call work
   charged, and Advanced/Poisoned flags. The boolean distinguishes local
   refusal from a lower Receipt whose zero Stage is StageNoEffects.
   LowerCallAttempted means lower Append was called, not that a physical
   WriteAt occurred.

   StageDurable advances planned end, counts, semantic state, and pending
   identity. StageNoEffects leaves cursor, event/operation admission,
   semantic state, and pending identity unchanged; retry at the same position
   is allowed if the refusal is corrected. Earlier work is not refunded.
   StageWriteAttempted and StageSyncUncertain poison the Session. A known end
   in a Sync-uncertain Receipt is not adopted for continuation. No append or
   operation handle is admitted from a poisoned Session; strict cold recovery
   is required. No uncertain result is refined from guessed bytes or offsets.

   Before lower append, validate candidate shape/semantics and replay the
   full candidate transcript atomically. Plan the 64-byte physical record and
   check its end against MaxJournalBytes before event encoding or writer I/O.
   Check event, operation, and work arithmetic before proportional allocation.
   Any attempted physical write or failed Sync poisons the Session even if
   bytes later appear readable.

5. **Budgets and work accounting.** MaxJournalBytes bounds declared absolute
   physical extent, including headers and padding. Negative fileSize or
   excess extent refuses before source reads. MaxReadBytes bounds aggregate
   requested ReaderAt bytes during one OpenSession, including block reads and
   padding probes. The declared extent must fit MaxReadBytes before scanning;
   each actual request checks cumulative length before the call. Preserve
   ReaderAt errors exactly.

   MaxEvents counts all one-event records; MaxOperations counts Intent
   records. Admit actual counts at the earliest observable boundary before
   extending the event slice or allocating semantic output. A fixed block may
   already have been read before its event count is observable. Do not
   preallocate an event slice from a configured maximum.

   MaxWorkUnits is deterministic accounting, not a CPU-time claim. It is
   cumulative across a successful OpenSession and all later calls on that
   Session, including aliases sharing its private state. A failed OpenSession
   returns only its per-call RecoveryReceipt; no Session or carried work state
   exists. Charge one unit per underlying ReaderAt call, DBRI Encode/Decode,
   event visited by
   each semantic Replay invocation, and logical lower append submitted.
   Reserve units before each corresponding call or proportional allocation.
   Each candidate Replay charges all candidate events, including prior
   history. A refused step is not invoked or charged; earlier work remains
   charged. Block bytes are bounded separately by MaxReadBytes. These units
   bound listed calls/visits, not arbitrary collaborator CPU cycles. Zero is
   a valid strict cap for every limit.

6. **Strict cold scan.** OpenSession performs no Sync and no write. After
   identity, interface, extent, and limit checks, scan the stable view with
   `storage-leveldb-log-replay-stream.NewWithReportPolicy` and a 64-byte
   logical-record cap. Reject any physical or logical report; do not use
   compatibility report-and-resume. Every record must decode as exactly one
   canonical DBRI event matching the caller token.

   Derive each physical offset, padding gap, and end from record-plan. Verify
   the planned zero through six-byte gap with one bounded exact read and
   require all gap bytes to be zero. Reject unplanned gaps, nonzero padding,
   overlap/order mismatch, and overflow. Decode the entire bounded event
   slice, then call `storage-lsm-run-intent-replay.Replay` once. No semantic
   output is exposed until all events and operation caps pass.

   Recovery is atomic: failure returns nil Session and no usable prefix or
   ownership observation. Success requires final planned end and
   LastRecordEnd to equal fileSize; an empty journal is valid only at size
   zero. The lower reader treats torn final fragments quietly as EOF and may
   skip reserved zero slots, so Next()==EOF is insufficient. Torn suffixes,
   skipped slots, unplanned gaps, and trailing bytes leave planned end short
   of fileSize and refuse the scan without changing lower reader behavior.

   A complete tail ending in Intent is a semantic pending tail, distinct from
   torn physical tail. Replay returns conservative Unknown/Uncertain. Only
   FinalizePendingUnknown can close it. An uncertain finalizer poisons the
   Session. Missing or ambiguous journal acknowledgement never synthesizes
   NoEffect or successful cleanup; this package grants no delete authority.

7. **Errors and progress.** Validate token, collaborators, extent, and limits
   before their corresponding I/O/allocation. During open, the first
   ReaderAt error, physical report, DBRI refusal, padding refusal,
   event/operation/work cap, replay error, or final-extent refusal is primary.
   Any failure returns no Session or partial observations.

   RecoveryReceipt reports ReaderAt calls/bytes, decoded records, charged
   work, and detached pending tuple on success. On refusal, counters describe
   attempted work only, not completeness or durability. Append local shape,
   handle, sequence, count/work, and physical-end checks precede codec
   allocation and lower Append. Preserve the exact lower error. A local
   refusal has LowerCallAttempted=false; lower StageNoEffects has it true and
   leaves state unchanged. Receipt reports whether Session advanced or
   became poisoned. Refusal returns no new handle, observation, or guessed
   offset.

8. **Validation.** Independent public-API models cover intent/result order,
   retry identity, pending tails, and handle isolation. Physical vectors cover
   exact one-event DBRI consumption, truncation, checksum/magic/version/
   reserved failures, multi-event refusal, canonical reachable padding zero
   and four, nonzero four-byte padding, skipped slots, and torn/trailing
   suffixes. Separate planner vectors cover all padding widths zero through
   six and exactly seven bytes remaining, including FIRST/LAST splits; these
   are lower-contract cases, not fabricated journal histories. Derive layouts
   at near-boundary remainders from record-plan; never assume fixed stride. Test
   each work/read/event/operation/extent refusal at its read, allocation,
   replay, or append boundary. Faults cover real WriterAt refusal, partial and
   full-write errors, Sync failure before/after bytes become visible, and
   recovery retries. StageNoEffects is a lower-layer receipt case but cannot
   be injected through this public journal API after its local preflight.
   Crash prefixes assert atomic nil output and no
   old-handle resume. Fuzz and mutation controls target limits, work,
   offsets/padding, and poison state.

9. **Not qualified here.** This is a bounded evidence journal, not a
   write-ahead filesystem transaction. It does not prove token freshness,
   physical ReaderAt/writer identity, power-loss behavior beyond supplied
   Sync contract, or that an observed run exists. It does not inventory or
   remove crash orphans, change original-input retirement, raise engine
   limits, or authorize host deletion. Engine integration and filesystem
   adapters remain separate.
