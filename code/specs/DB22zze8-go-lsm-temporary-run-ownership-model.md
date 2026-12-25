# DB22 — Model bounded temporary-run ownership across restart

1. **Boundary.** `storage-lsm-run-ownership-model` is a pure, caller-driven
   transition model for temporary-run evidence. It has no filesystem, retained
   directory, Store, engine, MANIFEST, WAL, namespace discovery, or ambient
   dependency. It neither writes durable evidence nor calls a cleanup adapter.
   A transcript consists of caller-supplied, already-classified Store attempt
   and cleanup observations; it is not raw journal replay, a write-ahead intent
   protocol, or a creation-acknowledgment protocol. Replaying such a transcript
   into a fresh model establishes deterministic model state only. It does not
   prove the evidence reached media or that a physical file has the named
   identity. Its API is `New`, `ObserveCreate`, `ObserveCleanup`, `Lookup`,
   `Snapshot`, `NamespaceToken`, `HighWatermark`, and `RecordCount`.

2. **Identity and Store lifetime.** A `RunIdentity` is exactly a nonzero
   `NamespaceToken` plus a nonzero Store-local `RunID`. A model binds to one
   nonzero namespace token. The caller must choose a fresh token for each Store
   lifetime whenever evidence or cleanup retries from an earlier lifetime may
   reappear. This is stricter than the retained-directory adapter's rule that
   the token only be unique while older files may remain. The model checks
   token equality but cannot prove freshness, randomness, secrecy, or physical
   namespace binding. It never derives identity from a generated basename or
   inventory entry. Equal numeric IDs in different namespace tokens are
   distinct identities; evidence from another token is refused.

3. **Creation evidence.** The caller supplies each Store-issued run ID in
   order, beginning at 1, with an admitted `Created`, `NoEffect`, or `Unknown`
   outcome. All three consume the Store ID. `Created` records a known-created
   identity. `NoEffect` records a consumed ID with no created run. `Unknown`
   records an unresolved effect and is terminal in this model. Unknown is not
   later refined to Created by a second create observation. Missing/lost
   creation acknowledgment is not invented as Unknown unless the caller has
   separately classified it as such; an absent observation leaves a gap.
   Reusing an ID, supplying an ID gap, or exceeding
   `MaxRecords` is an atomic model-admission refusal; the model never fills a
   missing attempt with an invented `NoEffect`. Out-of-range create outcome
   values conservatively normalize to `Unknown`. To replay after restart, the
   caller builds a fresh model and replays the complete ordered transcript.
   Reapplying create evidence to an already advanced model is a typed
   duplicate-identity refusal.

   A model-admission refusal says nothing about whether an earlier physical
   Store operation had an effect and does not mark the transcript complete.
   A future caller must provision enough model capacity before physical
   operations are allowed. This model has no reservation adapter and does not
   make Store operations on the caller's behalf.

4. **Cleanup evidence.** Cleanup observations name the full identity and one
   of `Acknowledged`, `Refused`, or `Uncertain`. They are admitted only for a
   known-created identity. The caller labels `Acknowledged` only after its
   exact-ID cleanup contract acknowledges completion; this pure model cannot
   verify that assertion. A refusal or uncertain result keeps the known-created
   identity pending for an exact retry. A missing acknowledgment is no event
   and leaves prior state unchanged. `Acknowledged` records a terminal cleanup
   tombstone. Later cleanup evidence for that identity is stale and refused;
   it cannot change another identity or make the run live again. NoEffect and
   Unknown creation records never accept cleanup acknowledgment. Out-of-range
   cleanup outcome values conservatively normalize to `Uncertain`, never to
   acknowledgment. Pending status is evidence state, not permission to call
   `Remove` or delete a host object.

5. **State and work bounds.** `MaxRecords` bounds all admitted creation
   identities, including no-effect, unresolved, and cleanup-acknowledged
   tombstones. Records are never evicted, because eviction could permit stale
   identity reuse. A zero record cap is valid and refuses every creation
   observation atomically. `Snapshot` returns a detached copy sorted by RunID
   and contains at most `MaxRecords` entries. Cleanup observations do not
   allocate identity records and are not counted against `MaxRecords`. The
   model stores no transcript and has no replay helper; each transition uses
   expected O(1) map lookup/update, while a create insertion may trigger O(n)
   map growth for n admitted records. Snapshot copying and sorting take
   O(n log n) time and O(n) detached storage for n admitted records. The
   caller bounds transcript length and replay work.

6. **Transition rules.**

   | Current record | Evidence | Result |
   | --- | --- | --- |
   | No record; next contiguous ID | Create `Created` | Record known-created |
   | No record; next contiguous ID | Create `NoEffect` | Record no-effect |
   | No record; next contiguous ID | Create `Unknown` | Record unresolved |
   | Any record | Create for reused ID | Refuse; no state change |
   | Missing ID before a later create ID | Create | Refuse gap; do not infer effect |
   | Known-created, pending | Cleanup `Refused` or `Uncertain` | Remain pending; exact retry remains represented |
   | Known-created, pending | Cleanup `Acknowledged` | Record terminal cleanup tombstone |
   | No-effect or unresolved | Any cleanup outcome | Refuse; no cleanup ownership is established |
   | Cleanup-acknowledged | Any later cleanup outcome | Refuse as stale; no state change |

7. **Validation.** Tests use an independent transition oracle, table-driven
   boundaries, bounded exhaustive histories, property checks for atomic
   refusal and monotonic identity state, and deterministic fuzzing. Histories
   include interrupted or omitted creation evidence, explicit Unknown and
   NoEffect outcomes, missing and incomplete cleanup acknowledgments, refusal
   followed by retry, stale/repeated cleanup evidence, same IDs across
   namespace tokens, and capacity/gap refusal. `Created` records and snapshots
   are evidence only, never a safe-to-delete set. Original-input retirement
   remains caller policy; the model never mutates or retires IDs. Tests
   establish only behavior of the in-memory model and supplied event values.

8. **Not qualified here.** Durable journal encoding and replay, crash-safe
   append and acknowledgment ordering, held-directory identity binding,
   bounded inventory while the DB lease is held, physical cleanup, filesystem
   adapter recovery, engine adoption, publication acknowledgment, and temporary
   namespace caps remain separate work. The namespace token is an ordinary
   caller-supplied identity value, not a cryptographic proof.

9. **Model value copies.** `Model` values may be copied, but a copy is not a
   fork. Copies share one private state object containing namespace, limits,
   high-water mark, and retained records, so a transition through any copy is
   visible through every copy and cannot overwrite a later tombstone with a
   stale cursor. Callers serialize transitions across copies just as they do
   through one pointer; concurrent use is not supported. Call `New` to create
   an independent state fold, with a fresh namespace token when histories can
   cross Store lifetimes. A zero-value `Model` has no bound state: transition
   methods refuse with `ErrNilModel`, and read accessors return their empty
   values.
