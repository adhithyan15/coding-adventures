# storage-wal-frontier-reopen

`ReopenReady` first captures a Ready checkpoint, its selected frontier bank, and the protected redo plan. It then reconciles the four frontier copies, clears only the unprotected WAL suffix, and applies the captured images. The result retains each completed stage receipt; an error stops later stages and preserves prior receipts. `Ready` is true only after all stages succeed.

The caller serializes the durable device across the entire call, keeps its view stable, and starts without unrelated pending writes. After a failed stage, restart and repeat admission before retrying. The protected WAL prefix is retained for the later checkpoint protocol.
