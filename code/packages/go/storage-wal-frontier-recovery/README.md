# storage-wal-frontier-recovery

`Recover` selects exactly one durable recovery path from the checkpoint phase.
A Ready checkpoint reopens foreground WAL state; a Resetting checkpoint
continues the selected epoch advance. The returned report preserves the exact
observed checkpoint and only the selected lower report.

The caller supplies a fresh durable device view and holds an exclusive stable
interval for the complete recovery call. Empty or malformed checkpoint
reservations refuse before either path runs.
