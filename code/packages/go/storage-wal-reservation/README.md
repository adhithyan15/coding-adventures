# storage-wal-reservation

Captures a bounded fixed-page WAL reservation through the admitted page-I/O layer. `CapturePages` returns every owned raw page in physical order without classifying bytes. `Capture` uses the same checked capture path and then classifies the full record prefix, preserving the first validation, read, or scanner error. Both operations are read-only; a raw read refusal returns no partial pager or page slice.

Run `sh BUILD` on Unix. `BUILD_windows` lists the direct Go commands for Windows.
