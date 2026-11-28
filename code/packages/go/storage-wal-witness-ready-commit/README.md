# storage-wal-witness-ready-commit

This package gates WAL data replay on the current durable Ready checkpoint and
an acknowledged commit witness. It composes checkpoint capture, witnessed WAL
publication, and the existing redo pager in that order. If publication fails,
its exact receipt is returned and no redo writes begin; if redo fails, both the
checkpoint and acknowledged publication receipt remain available.

Call `Commit` while holding a stable serialized interval for the device. The
result reports the selected checkpoint, publication progress, and data replay
progress without hiding lower-layer errors.
