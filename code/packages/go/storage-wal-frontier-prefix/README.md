# WAL frontier prefix reader

`Read` captures ordinary, full-page WAL records from the log reservation through an already admitted committed LSN. It validates log/data geometry, bounds the requested rank to the reservation, reads only pages zero through that rank, and requires the final record to be a Commit. Slot errors preserve both the zero-based page and the original cause through `Unwrap`.

The returned WAL image bytes are owned by the records. A refusal returns a nil record slice, and the reader never accesses data pages, writes a block, or flushes. Callers must keep the supplied device view stable for the duration of the call.

```go
records, err := storagewalfrontierprefix.Read(device, logLayout, dataLayout, committedLSN)
```
