# storage-wal-frontier-append-admission

`Capture` admits the existing Ready checkpoint, four-copy frontier and protected redo plan, then verifies each page after the committed rank is byte-for-byte zero. It returns the exact detached admission snapshot on success and zero on refusal. A first suffix read or content refusal is reported as `storagewalfrontierprefix.SlotError` with the zero-based page and exact cause. The operation never writes or flushes.

The caller keeps one stable exclusive durable-device interval from capture through its later append. A valid suffix transaction left by an interrupted prior attempt is refused until the recovery path clears it. A full protected reservation has no suffix pages to read.
