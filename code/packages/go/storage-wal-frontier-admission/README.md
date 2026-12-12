# storage-wal-frontier-admission

`Capture` validates the log, data, checkpoint and two-bank frontier layout, then reads the selected durable checkpoint, its epoch's frontier bank, and exactly the WAL prefix protected by that frontier. It returns zero output on refusal and performs no writes or flushes. The caller must hold the device's durable view stable for the call.

The checkpoint's `PreviousLSN` belongs to the prior epoch. Current-epoch redo is bounded only by the selected frontier's `LastCommitLSN`. A selected Resetting checkpoint refuses before frontier reads. Successful output contains detached redo images in commit order; malformed records retain their first lower cause and zero-based input position.
