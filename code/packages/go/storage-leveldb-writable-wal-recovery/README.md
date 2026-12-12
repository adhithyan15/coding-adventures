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

`RecoverWithBudget` and `RecoverRootWithBudget` preserve the legacy functions
while applying the shared five catalog limits across all selected files. The
whole selection count and ordering are checked before prefix replay. Prefix
descriptor bytes and exact retained entries come from
`RecoverWithBudgetAndUsage` in that same replay pass. The newest WAL is opened
and stated once; its captured size is checked against the per-file and
remaining aggregate byte limits before active reads. The held writer receives
the per-file operation cap and the exact retained-entry allowance left by the
prefix. Any budget refusal returns no recovered prefix or writer and a
`StageNoEffects` receipt. Active byte refusals close the held descriptor
without reading it, truncating, or syncing. Earlier prefix replay remains
read-only.

Callers coordinate `Close` with whole `Writer` operations; this layer owns the
descriptor, while the held writer owns its operation state.

Run `sh BUILD` for native coverage, race, and vet checks. The focused mutation
controls are available with `python3 tools/check_mutations.py`.
