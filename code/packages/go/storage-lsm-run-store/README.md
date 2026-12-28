# storage-lsm-run-store

`storage-lsm-run-store` bounds disposable intermediate ordered runs behind an
injected namespace backend. It composes `storage-lsm-ordered-run` without
choosing filenames or touching a filesystem.

The caller serializes all operations and uses one writer at a time. A bounded
multi-pass merge can read each input run through verified EOF, finish and close
its output, then remove the prior pass by exact store ID. A run is not trusted
just because its reader opened: the advertised extent must match the sealed
receipt, and `RunReader` must reach EOF with the same verified receipt.

Copies of a constructed `Store` share its run ownership, ID high-water mark,
quotas, readers, and close state. `Writer` and `RunReader` keep the owner state
that issued them, even if the caller later assigns a different Store value to
the original wrapper. A zero-value Store has no shared owner; copying it before
Close leaves independent zero-value wrappers. Calls through every alias must
remain serialized and non-overlapping, including Backend callbacks; callback
reentry is unsupported. Store operations are not safe for concurrent use.

`OpenWithReceipt` is the diagnostic form of `Open`. It reports whether the
backend supplied a handle and whether failed admission attempted to close it,
including the exact close error. A close refusal does not claim that the
handle was released. The method returns the same primary admission error as
`Open`; `Open` remains available with its original signature. Batch execution
records a failed admission close refusal before it sweeps already-open
readers, without retrying the failed handle's close.

`Begin` reserves a new monotonic ID and the full configured maximum run size
before asking the backend to create. The backend classifies namespace outcomes
as `CreateCreated`, `CreateNoEffect`, or `CreateUnknown`. Only a confirmed
created ID is removable. A no-effect attempt consumes its ID and attempt
budget but releases its byte/run reservation. An unknown effect is retained
with its full reservation and cannot be opened or removed. Retrying always
uses a fresh ID.

Successful `Finish` plus successful file close seals a run and reduces its
accounting reservation to the exact encoded size. Partial or failed runs stay
charged at the maximum size until `Remove` succeeds. Remove retries the exact
ID; an observed `fs.ErrNotExist` completes cleanup after a lost acknowledgment.
`Writer.Abort` closes an unfinished file once without writing a footer. The ID
stays known-owned but unsealed and remains charged until `Remove` succeeds; it
cannot be opened. A successful `Finish` is irreversible, and later `Abort` is
a no-op. `Store.Close` also closes an active writer without a footer, closes
readers in ascending ID order, and becomes terminal, but does not delete
namespace entries. Explicit cleanup of known-created IDs remains available
afterward. Unknown files require a separate ownership proof and are
intentionally outside this API's cleanup authority.

After `Store.Close` has aborted its active writer, a later `Abort` returns the
writer's prior append error or recorded close result, including nil after a
clean close, without performing more I/O.

Error precedence preserves the first append/codec refusal over a later file
close error, which remains available through `CleanupError`. `Abort` follows
the same rule. `Finish` returns that primary error, otherwise its close error.
`Store.Close` returns the first close error in its fixed writer-then-reader
order; previously returned append errors do not replace close failures.

All limits are caller-supplied: attempt count also bounds retained ID metadata,
live run count bounds retained catalog entries, reader count bounds
Store-registered reader handles, and aggregate bytes include the conservative
reservation for any partial or uncertain run. A failed admission close refusal
has no Store reader slot, and its physical backend handle state remains
uncertain outside that logical count. The backend remains borrowed and must
stay usable through explicit cleanup.
