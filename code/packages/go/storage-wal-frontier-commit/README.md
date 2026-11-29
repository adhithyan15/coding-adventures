# storage-wal-frontier-commit

`Commit` admits a Ready checkpoint, reconciled four-copy frontier, protected WAL prefix, and empty suffix before effects. It appends the complete redo-only transaction, publishes its commit rank to all four frontier copies, and applies images only after all four publication barriers acknowledge. The result retains every completed stage receipt and stops on the first refusal.

The caller holds a stable exclusive interval over the durable device, keeps requested images stable, and begins without unrelated pending writes. A fully published frontier remains authoritative if data replay is interrupted and needs recovery.
