# DB22zzg8 — Bound the locked-create freshness inventory

1. **Boundary.** Add
   `CreateLockedRootWithDirectoryBudgetReceipt(root, limits,
   maxDirectoryEntries)` to Go `storage-leveldb-read-write`. It bounds the
   initial freshness inventory before bootstrap publication and returns the
   existing `CreateLockedReceipt` from DB22zzg7. Keep `CreateLockedRoot`,
   `CreateLockedRootWithReceipt`, their signatures, and their unbounded
   behavior unchanged. Do not raise any storage or engine cap.

2. **Audit and reused contract.** The sole unbounded pre-bootstrap freshness
   enumeration in locked creation is `checkFreshCreateDirectory`, which calls
   `fs.ReadDir(root.FS(), ".")` before checking allowed names. The bootstrap
   Linux adapter uses individual `Lstat` calls for fixed reserved names. The
   Linux retry assessment already requests `ReadDir(6)` after acquiring LOCK,
   accepts at most five entries, and uses one extra entry to refuse overflow;
   retry remains unchanged. The later `OpenRoot` recovery performs its
   existing single discovery/listing snapshot after bootstrap publication.
   That later enumeration is not covered by this new initial-freshness budget
   and remains unchanged.

   Reuse `storage-bounded-directory-listing.Collect` over a stream opened by
   `root.Open(".")` after lease acquisition. Preserve any nonnil stream
   returned with an open error because Collect owns and closes it. Its
   contract is:

   - It counts raw entries, preserves duplicates, and sorts detached names.
     LOCK and foreign entries count just like allowed names.
   - It does not preallocate from the limit. Requests are positive, bounded by
     the package batch size, and probe at most one entry beyond the cap.
   - Names are returned only after clean EOF and successful Close. Any error
     returns no partial names. An overlarge read batch is a protocol refusal;
     non-EOF read errors take precedence over returned entries, and open/read/
     protocol/entry/count errors remain primary over Close refusal. Close
     refusal is primary only after otherwise successful EOF.
   - The cap bounds entry count, not name bytes. Per-name storage relies on
     the supported Linux filesystem component-name limit; there is no
     independent encoded-byte cap in this API.

3. **API and ordering.** The signature is
   `CreateLockedRootWithDirectoryBudgetReceipt(root, limits,
   maxDirectoryEntries uint64) (DB, CreateLockedReceipt, error)`. Preserve:

   1. Nil root returns `ErrNilDirectory` before acquisition.
   2. Acquire and hold the directory lease before opening the inventory
      stream. Preserve the exact lower `AcquisitionReceipt` and acquisition
      error behavior. Successful acquisition may create or open LOCK.
   3. Collect one bounded snapshot and apply the existing allowlist: LOCK,
      CURRENT, MANIFEST-000001, 000002.log, and the known CURRENT temporary
      name. Within-cap foreign names retain `ExistingDirectoryEntryError`,
      choosing the first foreign name from the sorted snapshot.
   4. Only after Collect succeeds and names pass validation may bootstrap
      adapter Open and Publish run; then preserve DB22zzg7 ordering.

   The cap is inclusive and counts all raw entries, including LOCK and
   duplicates. Zero is valid; after a successful Linux lease, LOCK normally
   makes zero refuse. Exactly-at-cap succeeds only after EOF; cap-plus-one
   returns `storage-bounded-directory-listing.ErrEntryLimit`. Collection
   finishes before name validation, so over-cap takes precedence over a
   foreign-name error. A finite directory with `MaxUint64` follows the same
   streaming path; the limit itself is never used for allocation.

4. **Refusal and authority.** On stream open/read/protocol/count/Close or
   allowlist refusal, preserve the exact primary error. The outer
   `CreateLockedReceipt` records one lease Close attempt and its exact error.
   Do not open the bootstrap adapter, publish, open rotation, or call OpenRoot
   after inventory refusal. No stream-cleanup receipt is added; stream error
   precedence stays Collect's. Do not remove or rewrite any existing entry,
   grant cleanup authority, or claim overall no-effect: LOCK acquisition may
   already have created/opened LOCK, and a failed/capped scan is not a
   complete physical inventory claim.

   Only the new budgeted method uses Collect. Existing create methods continue
   using the existing unbounded checker and preserve their current receipts
   and errors. No capabilities or lower adapter contracts change.

5. **Evidence.** Test zero, exact, one-over, small, and `MaxUint64` caps;
   duplicates; sorted within-cap foreign names; atomic refusal without partial
   names; nonnil stream plus open error with a Close refusal; read, cap, and
   successful-EOF Close failures. Check exact error identity and one stream
   close. Native tests confirm LOCK counts after lease acquisition, exact-cap
   creation can continue, over-cap prevents bootstrap/Publish/rotation/OpenRoot,
   and existing/foreign names remain untouched. Verify the lease cleanup
   observation and old unbounded API receipt/error projection. These tests
   prove callback and stream facts, not completeness under concurrent
   noncooperating writers.
