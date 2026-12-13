# storage-leveldb-manifest-tail-restore

This package combines `RecoverView` with the generic log tail repair operation
for one stable caller-owned manifest descriptor. It requires full replay and
semantic VersionSet validation before any physical effect. It truncates only
to the last admitted VersionEdit end and syncs exactly once, including when the
extent is already clean.

`Restore` returns the recovered snapshot only after both semantic recovery and
the durability barrier succeed. Replay failures cause no writes; truncate or
sync failures preserve the repair receipt and raw error while withholding the
snapshot. The caller owns and serializes the descriptor and handles retries.
