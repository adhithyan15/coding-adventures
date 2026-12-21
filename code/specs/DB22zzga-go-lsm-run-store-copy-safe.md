# DB22 — Keep Store value copies on one bounded owner

1. **Defect and boundary.** `storage-lsm-run-store.Store` is exported and
   `New` returns `*Store`, so callers can copy its value. The current struct
   combines shared maps with copied scalar IDs, quotas, active-writer, and
   close state. A serialized copy can diverge from the other copy's quota
   view. With MaxRuns 2, alternating Unknown/NoEffect Begin calls through two
   copies currently admits three potentially-created IDs while both copies
   share one Backend. This is a functional quota defect, not a concurrency
   claim.

   Fix the owner boundary without changing public method signatures, removing
   safe value-copy behavior, weakening quotas, or adding engine integration.
   Calls through every alias remain serialized and non-overlapping, including
   Backend callbacks; reentry from a Backend callback is unsupported. Batch
   and multipass keep using the same public Store API.

2. **One private owner.** Store contains one pointer to an unexported owner
   state. `New` validates its arguments and creates an independent state
   containing the borrowed Backend, immutable Limits, next ID/exhaustion
   state, attempts/live-run/retained-byte counts, catalog records, active
   Writer, open RunReaders, and terminal Close result. Every value copy of a
   constructed Store shares this pointer. Begin, OpenWithReceipt, Remove,
   Close, and accounting getters then observe or mutate one state. There is
   no global mutable zero-value owner.

   One owner state binds exactly one Backend. Independently constructing
   multiple Stores around the same Backend remains forbidden because their
   IDs could alias. Value copies alias one Store and do not create another
   backend binding.

3. **Handle issuer identity.** Writer and RunReader retain the private owner
   state that issued them, not a pointer to an exported Store wrapper. Their
   Append/Finish/Abort/Close/Next/Verified behavior and cleanup callbacks stay
   bound to that state. Reassigning a `*Store` wrapper to another Store value
   cannot redirect a live handle to another Backend, counters, record, reader
   map, or Close state. Other aliases to the old owner remain usable; handles
   do not migrate to the reassigned wrapper.

   Copies made before or after Begin/Open share quotas, records, active-writer
   exclusion, reader slots, terminal state, Backend calls, and close errors.
   Close through any alias closes the shared active Writer and readers once,
   records the existing first error/order, and makes the shared owner
   terminal. Explicit Remove of known-owned IDs remains allowed after Close.
   Unknown creation remains non-removable. NoEffect consumes a shared
   monotonic ID and attempt quota but creates no record. Removed IDs cannot be
   reused because the high-water is shared.

4. **Nil and zero-value behavior.** Preserve existing observations without a
   global mutable empty state. A nil `*Store` receiver returns ErrNilBackend
   from Begin, Open/OpenWithReceipt, and Remove; Close returns nil; getters
   return zero. An uninitialized `Store{}` has no owner: Begin returns
   ErrAttemptLimit, Open/OpenWithReceipt and Remove return ErrUnknownID, Close
   returns nil, and getters return zero. OpenWithReceipt retains the requested
   ID in the receipt. After Close on a zero Store value, that wrapper enters
   its own private closed empty state: Begin and Open return ErrStoreClosed,
   Remove remains ErrUnknownID, and repeated Close returns nil. Value copies
   made while wrappers are zero-valued remain independent because no shared
   owner exists yet; closing one must not mutate the other. New is the only
   way to create a usable owner with a Backend.

5. **Error and capability compatibility.** Preserve existing callback order,
   consumed IDs, run/reader admission, exact primary error identities, cleanup
   receipts, and Close-once behavior for existing pointer callers. Backend
   remains borrowed and usable through explicit cleanup. No host API, ambient
   service, capability grant, physical-release claim, namespace freshness
   proof, deletion permission, or retained-directory adapter change is added.

6. **Regression contract.** First commit a public-API regression that fails
   on the current base. Copy before transitions, use MaxRuns 2, alternate
   Unknown creates through the original and NoEffect Begin calls through the
   alias. Under shared ownership, callback IDs remain globally fresh: 1, 2,
   3, 4; a fifth outcome that would create another run must refuse before a
   fifth Backend callback. The test must not require duplicate IDs as fixed
   behavior. Both aliases report shared counts within every attempt, live-run,
   reader, and retained-byte cap.

   Cover aliases before/after Begin and Open; Unknown, NoEffect, Created,
   sealed, removed, and close-refused states; shared active-writer and
   reader-per-ID/global admission; terminal Close and exact-once callbacks;
   wrapper reassignment with active Writer/RunReader handles; nil/zero
   receivers; and primary/cleanup error identity. A bounded independent alias
   model covers short outcome traces. Fuzz and mutation controls detect
   scalar/map divergence, stale ID reuse, split handle ownership, duplicate
   cleanup, and quota bypass. Re-run Store, batch, and multipass contracts.

7. **Not claimed.** This makes copies of a constructed Store share one
   in-memory owner. It does not add concurrent-call safety, make independent
   Store instances share quotas, prove Backend namespace uniqueness, discover
   old files, or change physical ownership and cleanup rules.
