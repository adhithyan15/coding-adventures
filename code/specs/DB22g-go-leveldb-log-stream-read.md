# DB22g — Read a strict LevelDB logical log stream

Compose the checked LevelDB block opener, physical cursor and
bounded logical reassembler in Go `storage-leveldb-log-stream-read`.
Use `New(reader io.ReaderAt, fileSize int64, maxRecordBytes int)
(Reader, error)`, `(*Reader).Next() (Record, bool, error)`, and
`(*Reader).Offset() int64`. Each completed Record contains its
first physical fragment's absolute Offset and detached Bytes. The
reader takes one stable file-size view, and its caller serializes use.

Validate the nil reader interface, signed file size and record
limit before retaining inputs, using the existing exact-reader,
block-opener and reassembly errors. Start at physical offset zero.
Read one aligned observation through the checked opener only when
needed. Decode physical fragments through the cursor and assemble
them in strict order. Return a FULL or closed FIRST-to-LAST chain
exactly once. Never fetch a subsequent block just to return an
already completed record. Empty records and the zero-payload FIRST
at the end of a full block follow their lower contracts.

At a fully exhausted block with additional file bytes, advance to
the next aligned start only if the observed extent proves that start
fits. At an exhausted file, report stable end if no record is
pending. Return `ErrIncompleteRecord` if a fragmented record is
still pending. Return the exact lower error for a read, physical
frame or reassembly refusal. Do not emit bytes from a refused or
incomplete logical record. Offset reports the physical evidence
position. It stays at the failed frame's start, the attempted block
start on I/O failure, or the file end for an incomplete logical record.
At normal exhaustion it reports the signed file end. Errors are sticky and prevent further
I/O. A zero reader is empty and does not issue reads.

Check independent physical log histories, exact record offsets
and bytes, no extra read for already complete records, failures
between frames and blocks, changed source data beneath the declared
size, concurrent independent readers, and large signed file-size
observations with bounded work. Use both recipes, race, vet, guided checks, named mutation controls, i386 execution, Windows
compilation and exact build graphs. Add a separate compatibility
replay policy for preallocation, torn final records and block resync
before interpreting manifest edits.

[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
