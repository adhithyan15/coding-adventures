# DB21o1 — Read an exact byte range with ReaderAt

Add `storage-exact-read-at`, a standalone Go package using only the
standard library. It implements the single-call, exact-read behavior
needed by both the SST footer and the framed-block reader, so they can
share the same count and error rules.

```go
func Read(reader io.ReaderAt, destination []byte, offset int64) error
```

Reject a nil ReaderAt interface before range checks. Require a
nonnegative offset and a representable signed exclusive end
(offset plus destination length). Check before adding to prevent
overflow. An empty destination at a valid offset succeeds with zero
reads. For other valid inputs perform exactly one ReadAt on the
caller's destination. An impossible reported count outside the
destination bounds fails with a typed error even if the reader reported
another error. A short count preserves a reader error exactly, and a
short count with nil error returns a typed error. A full count accepts
nil or the exact sentinel io.EOF, and preserves other errors,
including wrapped or joined EOF values.

The method retains no byte slices and allocates no data buffers.
ReaderAt can change destination bytes even on error. The callers
decide whether and when to publish any raw bytes from their private
buffers. The method does not add retries or bounds on an otherwise
valid nonempty destination allocation owned by a caller. A concrete
typed nil is handled according to its ReaderAt method.

Check the complete count/error cross-product using traced inputs.
Cover the signed file boundary, empty reads, fail-before-I/O order,
wide invalid counts, wrapped and joined EOF, zero allocations for a
valid range, and independent calls. Qualify both recipes, Linux/386
execution, Windows compilation, fuzz, race, and mutation controls.
Footer acquisition and framed-reader composition are separate slices.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
