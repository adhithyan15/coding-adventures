# DB22zzg7 — Observe cleanup around locked database creation

1. **Boundary.** Add `CreateLockedRootWithReceipt` to the Go
   `storage-leveldb-read-write` package. It reports the lower directory-lock
   acquisition receipt, bootstrap publication receipt, failed/successful
   `OpenRoot` recovery receipt, and helper-owned resource transfer and Close
   attempts. Keep `CreateLockedRoot` and `CreateReceipt` source-compatible.
   The new receipt is evidence of returned calls and ownership transfer only;
   it does not prove a physical descriptor, adapter handle, or kernel lease
   was released, and it grants no retry, delete, or cleanup authority.

2. **Audited ordering and error precedence.** Preserve this sequence and all
   existing primary error identities:

   1. A nil `*os.Root` returns `ErrNilDirectory` before directory-lock
      acquisition.
   2. Acquire the directory lease. Acquisition refusal returns its exact
      error without running freshness, bootstrap, rotation, or `OpenRoot`.
   3. Check the fresh-create directory. On refusal, attempt the acquired
      lease's `Close` once, then return the exact freshness error.
   4. Open the bootstrap adapter. On refusal, attempt the acquired lease's
      `Close` once, then return the exact adapter-open error.
   5. Publish bootstrap data, then call the bootstrap adapter's `Close` once
      regardless of publish success. A publish error remains primary even if
      adapter Close also refuses; attempt lease Close after adapter Close.
      If publish succeeded and adapter Close refuses, that exact close error
      is primary; attempt lease Close after it. If both succeed, continue.
   6. Open the rotation adapter. Preserve the existing behavior: its open
      error is retained on the eventual DB and does not prevent `OpenRoot`.
   7. Mark `OpenAttempted` immediately before calling `OpenRoot`. Preserve its
      exact returned recovery receipt even when it returns an error. On
      refusal, close a nonnil rotation adapter once, then the lease once, and
      return the exact `OpenRoot` error.
   8. On successful `OpenRoot`, transfer the lease and any nonnil rotation
      adapter into the DB. The later `root.OpenRoot(".")` attempt retains its
      existing behavior: failure marks flush unavailable but does not turn
      creation into a refusal.

   No cleanup error is joined, wrapped, or substituted for the primary error.
   The order of attempted cleanup calls is observable, but the receipt does
   not report physical release. The existing bootstrap publisher receipt is
   preserved on every path after Publish is called.

3. **Additive result.** `CreateLockedRootWithReceipt(root, limits)` returns
   `(DB, CreateLockedReceipt, error)`. `CreateLockedReceipt` contains:

   - `Acquisition`: the exact
     `storageleveldbdirectorylock.AcquisitionReceipt` from
     `AcquireWithReceipt`. This is the lower raw-handle-to-lease stage. Its
     `LeaseTransferred` means the lower package returned a usable lease to
     this helper; it does not mean the lease was transferred to a DB.
   - `DirectoryLease`: outer helper ownership fields `Acquired`,
     `Transferred`, `CloseAttempted`, and `CloseError`. `Acquired` means this
     helper received the usable lease. `Transferred` means that lease was
     attached to a successfully returned DB. Cleanup fields describe only an
     outer `Lease.Close` call made by this helper before return.
   - `Bootstrap`: the publisher's existing receipt, including on publish or
     adapter-close refusal.
   - `BootstrapAdapter`: the same outer ownership and Close fields as the
     lease. It is acquired after bootstrap adapter Open succeeds and is
     closed exactly once after Publish. It is never transferred to the DB.
   - `RotationAdapter`: the same outer ownership and Close fields. A nonnil
     successfully opened adapter is either closed on failed `OpenRoot` or
     transferred to the returned DB. A nil adapter remains unacquired; its
     open error does not prevent `OpenRoot`, as before.
   - `OpenAttempted` and `Recovery`: `OpenAttempted` is true exactly when the
     helper entered `OpenRoot`; `Recovery` is the exact receipt returned by
     that call, including when it failed. If it was not entered, both remain
     false/zero. The legacy `CreateReceipt.Recovery` remains zero on failed
     creation and is populated only on successful `OpenRoot`, matching
     existing behavior.

   For a resource Close observation, `CloseAttempted` is true exactly when
   the helper called Close once. `CloseError` is the exact returned error;
   nil means only that the method returned nil. No helper retries a refused
   Close. Acquisition refusal can include a nonzero lower `Acquisition`
   receipt even though the outer `DirectoryLease` was never acquired.

4. **Lifecycle seam.** Keep the implementation as a per-call lifecycle value
   with narrow injected operations for lease acquisition, freshness checking,
   bootstrap adapter open/publish, rotation adapter open, and root open. The
   production wrapper uses `directorylock.AcquireWithReceipt` and the current
   concrete adapters. Do not use globals or fabricate host handles. Preserve
   these collaborator postconditions: acquisition returns a usable lease only
   with nil error, and returns no usable lease with an error; bootstrap Open
   returns a usable nonnil adapter only with nil error, and no usable adapter
   with an error; typed-nil resources are missing resources. Rotation Open
   may return a nil adapter with a nonnil error, which remains the existing
   optional-adapter case; it returns no usable adapter with any error. A nil
   rotation adapter with nil error is an invalid private seam result and
   refuses before `OpenRoot`. `OpenRoot` returns a DB with a nonnil owner state
   only on success and returns a zero DB on error; a nil-error unowned DB is
   invalid and closes any acquired rotation adapter before the lease. The
   production wrappers normalize missing resources to true nil interfaces.
   Resource-plus-error pairs are outside this private seam contract, not
   cleanup scenarios. Invalid nil-success results are rejected before the
   next callback and cannot publish a DB. Adapter Open errors retain their
   current primary behavior. Keep this seam private and do not widen required
   capabilities.

5. **Legacy projection.** `CreateLockedRoot` delegates to the same creation
   path, discards the additive-only observations, and returns the existing
   `CreateReceipt`. Its `Bootstrap` value remains the publisher receipt when
   publication ran. Its `Recovery` is copied only when creation succeeds;
   failed `OpenRoot` recovery evidence is available only from the additive
   receipt API. Preserve all existing return error objects, DB behavior, and
   `DB.Close` behavior.

6. **Scope exclusions.** Do not alter `checkFreshCreateDirectory` inventory
   behavior or add directory-entry bounds; issue #22206 owns that work. Do not
   change `OpenLockedRoot` or its receipt, bootstrap publication semantics,
   lock caps, deletion/retry behavior, or lower directory-lock implementation.
   The acquisition receipt only reports the qualified facts provided by the
   lower `AcquireWithReceipt` API; it cannot recover internal cleanup errors
   that lower APIs do not expose. The receipt does not decompose an adapter's
   internal Close into its underlying handle attempts.

7. **Evidence tests.** Cover nil-root precedence and zero evidence; lower
   acquisition refusal with and without attempted raw-handle cleanup; fresh
   directory refusal; bootstrap adapter open refusal; Publish error combined
   with adapter and lease Close errors; successful Publish combined with
   adapter and lease Close errors; successful bootstrap followed by rotation
   open refusal; failed `OpenRoot` with nonzero recovery evidence and both
   rotation/lease Close refusals; successful transfer; and the final flush-root
   refusal that still returns a DB. Assert exact primary and cleanup error
   identity, receipts, stage flags, and callback/close order. Test legacy
   `CreateLockedRoot` projection, including zero `Recovery` when `OpenRoot`
   fails. Native adapter and locked-create regressions remain required; seam
   tests establish only the injected lifecycle sequence and returned receipt
   facts.
