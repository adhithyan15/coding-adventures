# storage-wal-frontier-clear

`ClearSuffix` validates the admitted log/data layout and protected rank, then writes zero blocks from the first unprotected page through the end of the log. It does not read stored blocks. The receipt counts successfully written blocks and acknowledges only a successful final flush. An empty suffix returns an acknowledged zero-write receipt without issuing a flush.

The caller must keep the durable device view stable across frontier admission and clearing, reconcile dissenting banks before the call, and begin without unrelated pending writes. After a failed write or barrier, restart and repeat admission before retrying.
