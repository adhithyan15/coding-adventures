# storage-lsm-run-store

`storage-lsm-run-store` bounds disposable intermediate ordered runs behind an
injected namespace backend. It composes `storage-lsm-ordered-run` without
choosing filenames or touching a filesystem.

The caller serializes all operations and uses one writer at a time. A bounded
multi-pass merge can read each input run through verified EOF, finish and close
its output, then remove the prior pass by exact store ID. A run is not trusted
just because its reader opened: the advertised extent must match the sealed
receipt, and `RunReader` must reach EOF with the same verified receipt.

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
`Store.Close` closes owned handles once and becomes terminal, but does not
delete namespace entries. Explicit cleanup of known-created IDs remains
available afterward. Unknown files require a separate ownership proof and are
intentionally outside this API's cleanup authority.

All limits are caller-supplied: attempt count also bounds retained ID metadata,
live run count bounds retained catalog entries, reader count bounds open
descriptors, and aggregate bytes include the conservative reservation for any
partial or uncertain run. The backend remains borrowed and must stay usable
through explicit cleanup.
