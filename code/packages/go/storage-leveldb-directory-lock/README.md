# storage-leveldb-directory-lock

This package acquires one nonblocking Linux open-file-description write lock
on the existing `LOCK` file inside a caller-provided `*os.Root`. The lease
retains the opened descriptor and invokes its `Close` method once when any
lease copy closes. It memoizes the returned error. A nil return is only the
method acknowledgment; it does not independently prove physical descriptor
closure or lock release. The conventional `LOCK` entry remains in place.

Callers must keep the `LOCK` namespace stable while the lease is held. The
kernel lock belongs to the opened file identity, not to the directory entry;
replacing or unlinking the entry can create a different lock identity. Linux
is the supported first profile. Other platforms fail closed with
`ErrUnsupported`.

`AcquireWithReceipt` is the additive form of `Acquire`. It returns an
`AcquisitionReceipt` that distinguishes a returned handle, lease ownership
transfer, and one cleanup `Close` attempted before acquisition refusal. The
returned primary error is unchanged; `CloseError` holds the exact separate
cleanup result. A nil close error reports only what `Close` returned and does
not prove physical descriptor closure or lock release. A failed cleanup adds
no retry or unlink authority. The legacy `Acquire` keeps its existing result
and error behavior and discards this receipt.
