# storage-leveldb-writable-wal-recovery

This package replays every selected WAL except the newest through the existing
read-only catalog recovery, then opens the newest exact basename once through a
caller-supplied writable opener. It restores that same descriptor and hands it
to a held WAL writer, retaining the detached earlier replay, exact active log,
and writer together under one `Recovered` owner.

Empty or incorrectly ordered logs are refused before log I/O. Earlier replay
errors prevent any newest-log open. If active open or restoration fails, the
descriptor is closed once and no partial result escapes. `Close` owns and
releases the newest descriptor exactly once. `RecoverRoot` binds both read-only
and writable access to one caller-owned `os.Root`.

Callers coordinate `Close` with whole `Writer` operations; this layer owns the
descriptor, while the held writer owns its operation state.

Run `sh BUILD` for native coverage, race, and vet checks. The focused mutation
controls are available with `python3 tools/check_mutations.py`.
