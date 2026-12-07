# DB21t1 — Write an exact byte range with WriterAt

Add `storage-exact-write-at`, a standalone Go package using only
the standard library. It provides checked byte-range writes for a
table writer and other file adapters.

```go
func Write(writer io.WriterAt, source []byte, offset int64) error
```

Validate a nil WriterAt interface first. Require a nonnegative
signed position and a representable exclusive end, checking before
addition. An empty source at a valid position succeeds with zero
writes. For every other valid request, issue exactly one WriteAt
with the supplied source. Refuse a count outside the declared
source length with a typed error, even if a writer error accompanies
it. Preserve the exact writer error for valid counts, including
a full count. A short count with nil error returns a typed error.
A full count with nil error succeeds.

The method borrows the source for the call and retains no bytes.
The device may persist a prefix when it reports an error. The caller
owns retry and publication policy. A concrete typed nil WriterAt
follows its declared method behavior.

Check exact signed bounds, empty input, every reported-count class
crossed with device errors, simultaneous independent sources, and
range refusal before I/O. Qualify allocation-free dispatch, both
recipes, guided fuzz, mutation controls, Linux/386 execution,
Windows compilation and the exact graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
