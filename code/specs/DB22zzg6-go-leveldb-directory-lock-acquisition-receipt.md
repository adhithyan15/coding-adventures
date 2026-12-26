# DB22zzg6 Observe directory-lock acquisition cleanup

Add an additive `AcquireWithReceipt(root *os.Root) (Lease,
AcquisitionReceipt, error)` API to the Go `storage-leveldb-directory-lock`
package. Keep `Acquire(root)` and `Lease.Close()` source-compatible. Legacy
`Acquire` delegates to the same acquisition path and discards the receipt, so
its validation, file-operation order, primary error identity, and platform
behavior remain unchanged.

`AcquisitionReceipt` records only facts observed by one call:

| Field | Meaning |
| --- | --- |
| `HandleAcquired` | `OpenFile("LOCK", ...)` returned a usable nonnil handle without an error. |
| `LeaseTransferred` | The lock was obtained and that same handle was returned in a nonzero `Lease`. |
| `CloseAttempted` | A post-open acquisition refusal invoked `Close` exactly once before returning. |
| `CloseError` | The exact error returned by that one attempted cleanup `Close`; nil means only that the call returned nil. |

The receipt never claims a physical descriptor was closed, a kernel lock was
released, or the `LOCK` directory entry was created, removed, or left
unchanged. `HandleAcquired=false` means no usable handle was returned by the
open operation; it does not prove that an operation which itself returned an
error had no external effect. A close refusal is evidence only: it grants no
retry, remove, unlink, or other cleanup authority.

On a nil root, preserve `ErrNilRoot` precedence and return a zero receipt
without opening. On non-Linux systems, preserve `ErrUnsupported` and do not
touch `LOCK`; the zero-receipt result does not claim that the supported Linux
path was attempted. On Linux, preserve this order: open `LOCK` with the
existing flags, stat the returned file, require a regular file, then request
the nonblocking whole-file OFD write lock. A successful open sets
`HandleAcquired=true`. Stat failure, nonregular admission refusal, or lock
failure attempts one `Close` and returns the same primary error as before,
with `CloseAttempted=true` and its exact `CloseError`. Lock contention still
returns the existing `*BusyError` with its original syscall cause and
`errors.Is` behavior. Success returns the existing lease over the opened file,
sets `LeaseTransferred=true`, and does not attempt a cleanup close. A later
`Lease.Close` remains the lease owner's operation and is not described by the
acquisition receipt.

Keep nil-root and unsupported checks ahead of platform I/O. The private
per-call test seam may inject only the lifecycle operations needed by this
sequence: open, stat, lock, and close. It must not use package globals, alter
process state, or fabricate native descriptors. The injected open operation
must return either a nil handle with an error, or a usable, non-typed-nil
handle with nil error, matching `os.Root.OpenFile`'s result contract. A
handle-plus-error pair is invalid seam behavior and is not an acquisition
receipt case. A nil handle with nil error, including a typed-nil handle hidden
inside an interface, is also invalid: refuse before stat or lock, with no
acquired-handle or cleanup claim. The production `os.Root` adapter must
normalize a genuine nil result before converting any concrete resource to an
interface. If injected stat returns nil or typed-nil information with nil
error, refuse before lock, attempt one close, and report the acquired handle
and cleanup result with a private invariant error. Tests use file-like fakes
only through this seam.

Do not change `Lease` copy/close semantics: copies share one `sync.Once`, a
zero lease closes successfully, and a transferred lease owns the descriptor
until its `Close` method is called. That call's nil return acknowledges only
the method result; it does not prove physical descriptor closure or kernel
lock release. Preserve `Acquire`'s existing `BusyError` wrapping and
nil-root-before-unsupported precedence.

Tests cover open refusal and nil resources, nil root and unsupported platform,
success transfer, stat/type/lock refusals, exact primary and cleanup error
identity including simultaneous errors, one attempted close per post-open
refusal, and copied-lease close-once behavior. Keep the existing native kernel
contention tests as evidence for the production adapter. Unit tests for the
injected seam establish only the seam's callback sequence and receipt fields;
they do not establish physical close success or descriptor cleanup on a
particular host.

This slice exposes lower-layer acquisition evidence only. It does not thread
the receipt into `storage-leveldb-read-write`, change failed-create receipts,
alter required filesystem capability grants, or raise any engine cap. The
existing higher-level locked-open receipt and its ownership scope stay as-is.
