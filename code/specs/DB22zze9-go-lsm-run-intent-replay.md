# DB22 — Replay bounded temporary-run intent and result evidence

1. **Boundary.** `storage-lsm-run-intent-replay` is a pure, caller-driven
   classifier for typed run-operation evidence. It depends on
   `storage-lsm-run-ownership-model` to build the resulting ownership
   observations. It has no Store, filesystem, directory, engine, durable
   journal, codec, clock, or ambient dependency. Evidence values are already
   trusted and scoped by their caller; replay does not establish that they
   were persisted or correspond to a physical file. It grants no host cleanup
   authority and does not change engine limits.

2. **Existing contracts and transport boundary.** The repository already has
   bounded `storage-record-frame` framing with length and CRC validation,
   ordered `storage-wal-scan` / `storage-wal-recovery` prefix rules, and
   `storage-wal-append` receipts that distinguish attempted writes from an
   acknowledged barrier. LevelDB log fragments and replay similarly separate
   physical fragment checks from logical record recovery. Those contracts do
   not pair temporary-run create or cleanup intents with exact results, and
   they do not bind a result to a retry operation identity. This package
   therefore defines only the semantic fold over fixed-size typed events. A
   future transport may reuse `storage-record-frame` after separately
   specifying encoding and durable append acknowledgement.

3. **Identity and event shape.** Each event carries a nonzero
   `NamespaceToken`, nonzero Store-local `RunID`, nonzero lifetime-wide
   `OperationID`, and operation kind (`Create` or `Cleanup`). The namespace
   token must be fresh for each Store lifetime whenever old evidence can
   reappear; the classifier checks token equality but cannot prove freshness,
   secrecy, or physical namespace binding. `OperationID` starts at one and
   increases contiguously across every create and cleanup intent in that
   lifetime. Create RunIDs also start at one and increase contiguously across
   create intents. A cleanup operation names an identity previously classified
   as Created. The event is one of `Intent` or `Result`; a result repeats the
   complete namespace, run, operation, and kind tuple of its intent.

4. **Replay API and bounds.** `Replay(namespaceToken, events, limits)` consumes
   one ordered slice of fixed-size scalar events and returns ordered ownership
   observations plus an optional exact pending tail. `Limits.MaxEvents` bounds
   the input event count and replay work. `Limits.MaxOperations` bounds
   admitted intents, ownership records, and returned observations. Zero caps
   are valid. There are no variable-size event payloads, so this API has no
   independent encoded-byte budget. A future byte codec must enforce its own
   input and decoded-payload byte limits before constructing events. Replay
   allocates no result proportional to input until event and operation caps
   have been admitted.

5. **Pairing and classification.** At most one intent may be pending. An
   intent must use the next contiguous `OperationID`; a create intent must
   also use the next contiguous `RunID`. A cleanup intent is admitted only for
   a known-created run. Its result must exactly match the pending full tuple.
   A result with no pending intent, an out-of-order operation, a duplicate,
   a mismatched namespace/run/operation/kind, an invalid event shape, or a new
   intent while one is pending refuses the entire replay. It returns the zero
   result and no usable prefix observations.

   A paired create result maps `Created`, `NoEffect`, or `Unknown` to the
   corresponding ownership-model create observation. A paired cleanup result
   maps `Acknowledged`, `Refused`, or `Uncertain` to the corresponding cleanup
   observation. Unknown/default raw result classifications remain
   conservative: they map to `Unknown` for create and `Uncertain` for
   cleanup. NoEffect is accepted only when explicitly present as a create
   result; a missing result never synthesizes NoEffect.

6. **Crash tail and retry.** If the last input event is an intent with no
   matching result, replay succeeds with one exact pending-tail descriptor and
   a terminal conservative observation: create becomes `Unknown`, cleanup
   becomes `Uncertain`. The result sets `AllIntentsPaired=false`; otherwise it
   is true. This flag describes pairing in the supplied input only. It is not
   a physical inventory or durability claim. Unknown is terminal in the
   ownership model. If later evidence contains the missing result, the caller
   must replay the complete ordered transcript into a fresh model. There is
   no API that mutates an already advanced Unknown into Created.

   A refused or uncertain cleanup result leaves the known-created run
   available for a retry observation. The retry uses a new contiguous
   `OperationID` for the same run. An old result cannot satisfy a later retry:
   results match only the exact currently pending tuple. An acknowledged
   cleanup leaves the ownership model's terminal tombstone; later cleanup
   intents for that run refuse.

7. **Transition table.**

   | Current protocol state | Evidence | Result |
   | --- | --- | --- |
   | No pending intent | Next create intent and next RunID | Hold exact create tuple |
   | No pending intent | Cleanup intent for known-created run | Hold exact cleanup tuple |
   | Pending intent | Exact matching result | Emit one classified ownership observation; clear pending |
   | Pending create intent at end of input | Missing result | Emit CreateUnknown and exact pending tail; pairing flag false |
   | Pending cleanup intent at end of input | Missing result | Emit CleanupUncertain and exact pending tail; pairing flag false |
   | Any state | Result without exact pending tuple | Refuse atomically |
   | Any state | Duplicate, gap, stale, or out-of-order intent | Refuse atomically |
   | Pending intent | Another intent before its result | Refuse atomically |
   | Any malformed event or exceeded cap | Any evidence prefix | Refuse atomically; return no observations |

8. **Validation.** Tests use an independent bounded transition oracle and
   compare public `Replay` results for every prefix of short operation
   histories. Histories cover create and cleanup intent/result pairing,
   missing and explicit Unknown results, explicit NoEffect, successful and
   refused cleanup, retries with new operation IDs, duplicate and stale
   results, mismatched tuples, gaps, cross-namespace evidence, operation and
   event caps, and atomic refusal after an otherwise valid prefix. Fuzzing is
   deterministic and bounded. These tests qualify only the in-memory
   classifier and supplied evidence values.

9. **Not qualified here.** Event encoding, frame checksum selection, append
   and sync acknowledgment, journal retention, physical directory and lease
   binding, reconciliation against on-disk files, inventory, exact cleanup
   adapters, engine adoption, and crash durability remain separate work. The
   namespace token and operation IDs are ordinary caller-supplied identifiers,
   not cryptographic proofs.
