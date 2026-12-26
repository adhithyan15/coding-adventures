# DB22zzg5 — Observe cleanup after a refused locked open

1. **Boundary.** Add an additive cleanup receipt to the bounded locked reopen
   entry point in Go `storage-leveldb-read-write`. The existing database lease
   and rotation adapter are created before discovery/recovery; when the
   callback refuses, the common helper attempts to close the adapter and then
   the lease, but drops those two returned errors. The receipt exposes those
   outer close attempts while retaining the existing primary error and WAL
   recovery receipt. It does not prove a physical descriptor or kernel lease
   was released, nor does it grant retry, removal, or other authority.

2. **Audited contracts and scope.** Preserve the existing order:
   `directorylock.Acquire(root)`, `wallinuxdirectory.Open(root)`, then the
   injected discovery/recovery callback. If that callback returns an error,
   close a nonnil rotation adapter once, then close the acquired lease once,
   then return the callback's WAL receipt and exact primary error object.
   Do not join, wrap, or replace the primary error with cleanup errors. If the
   callback succeeds, transfer the acquired lease and nonnil adapter into the
   returned DB; do not close them in the open helper. The later DB close path
   and its first-error behavior remain unchanged. A rotation-adapter open
   error continues to be stored as the DB's existing rotation error and does
   not prevent the callback from running.

   `directorylock.Acquire` returns a zero lease with an error, including
   `ErrNilRoot` for a nil root and `ErrUnsupported` on unsupported platforms;
   it returns a usable lease only with nil error. Linux acquisition can
   attempt to close its raw file on stat, type, or lock failure, but does not
   expose those internal close errors. The Linux rotation adapter's `Open`
   returns nil on failure; it may close a cloned root internally and does not
   expose that internal close result. Its public `Close` is idempotent and
   returns the retained-directory owner's first error after that owner
   attempts its root and directory close. These lower acquisition/close
   details are outside this receipt. The receipt's adapter `CloseError` is
   only the adapter-level returned error; it does not identify which
   underlying handle failed. Unsupported-platform behavior and root/error
   precedence remain unchanged.

3. **Additive API.** Add
   `OpenLockedRootWithRecoveryBudgetReceipt` with the same arguments as
   `OpenLockedRootWithRecoveryBudget`, returning
   `(DB, LockedOpenReceipt, error)`. Keep
   `OpenLockedRootWithRecoveryBudget` and the other legacy locked-open method
   signatures unchanged. The legacy bounded method delegates to the
   receipt-bearing method, returns `LockedOpenReceipt.Recovery` as its
   existing WAL receipt, and returns the exact same primary error value.

   `LockedOpenReceipt` contains the existing WAL recovery receipt and separate
   `RotationAdapter` and `DirectoryLease` close observations. Each observation
   contains `Acquired`, `Transferred`, `CloseAttempted`, and `CloseError`.
   `Acquired` means the helper received a usable resource from its successful
   acquisition call; it does not prove that acquisition never opened a lower
   handle on an earlier refused path. On callback refusal, each nonnil
   acquired resource has `CloseAttempted=true` exactly when its `Close` was
   called once. A nil resource has `Acquired=false` and
   `CloseAttempted=false`. A nil `CloseError` records a nil error return from
   that close call; it is not a claim about native state. On successful
   callback, acquired resources have `Transferred=true`,
   `CloseAttempted=false`, and no close error. Acquisition refusal has an
   empty receipt because this helper never receives a usable resource. The
   receipt observes only helper-owned adapter/lease cleanup performed before
   return; it is not a report of recovery callback cleanup, adapter acquisition
   diagnostics, or a later `DB.Close`.

4. **Narrow test seam.** Keep the common helper callback-based and inject a
   per-call lifecycle value containing only the lease-acquisition function
   and rotation-adapter-open function. The production wrapper supplies the
   existing concrete functions; it converts `Lease` by value into the closer
   interface only on nil error and normalizes a nil `*Adapter` to a true nil
   interface before returning it. Tests supply independent closers and a
   minimal rotation-directory fake. Do not modify package globals, mock
   native services, or widen public capabilities. Injected lease acquisition
   mirrors the production postcondition: it returns a usable nonnil closer
   only with nil error. Nil lease plus nil error is an invalid private-seam
   result. A nil interface, typed-nil closer, or zero-value
   `directorylock.Lease` is invalid; refuse with the private
   `errLockedOpenLeaseMissing` invariant error before rotation adapter Open
   or the discovery callback, so the helper cannot publish an unlocked DB. Rotation adapter absence remains optional because production
   `Open` can refuse and the existing callback still runs. The callback
   remains the existing seam for discovery and WAL-recovery refusal.

5. **Evidence tests.** Verify callback order and exactly-once close calls for
   discovery refusal, WAL-recovery refusal with a nonzero WAL receipt, each
   close error independently, and simultaneous adapter-plus-lease close
   errors. Assert the exact primary error identity, exact returned WAL
   receipt, exact cleanup error identities, and adapter-before-lease order.
   Cover a nil adapter, acquisition refusal, nil, typed-nil, and zero-value lease
   invariant refusals before adapter/callback, successful ownership transfer, nil-root
   precedence, and unsupported-platform refusal. A failed close
   remains a recorded refusal only; the helper never retries it, removes a
   file, or fabricates proof of release. Existing success behavior, legacy
   method receipts, and `DB.Close` behavior remain covered.

6. **Not qualified here.** This receipt does not expose close failures inside
   `Acquire` or adapter `Open`, track per-handle errors hidden by adapter
   `Close`, add retry/quarantine behavior, alter locked-create evidence, or
   claim native resource release. Those concerns remain separate contracts.
