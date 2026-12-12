# storage-bounded-directory-listing

`Collect` owns one stream returned by a caller callback, reads with positive
bounded `ReadDir(n)` requests, and returns sorted detached names only after
clean EOF and a successful close. It preserves duplicate names and counts all
raw entries. A strict zero limit still probes one entry, so it accepts an empty
stream and refuses a nonempty one.

The stream contract must honor each positive batch size. An overlarge batch is
rejected with `ErrReadDirProtocol` before any returned entry is inspected. The
package bounds the number of retained names, not an individual name's byte
length; callers must use a source with a bounded name size. The package does
not inspect basenames or assign meaning to names.

The open callback transfers ownership of any nonnil returned stream, even when
it also returns an error. `Collect` closes it once and preserves the first
open/read/protocol/entry/count failure over a close error. A close error after
otherwise successful EOF returns no names.

Close is deferred after ownership begins, so a panic from `ReadDir` or an
admitted entry's `Name` method still closes the stream before the panic
continues.
