# storage-leveldb-log-durable-append

This package composes the checked physical LevelDB log-record writer with one
`Sync` call. Callers provide the exclusive append offset and keep the payload
stable during the synchronous operation.

`Append` returns a `Receipt` and preserves the exact returned error. Its stage
distinguishes validation with no effects, an attempted but incomplete physical
append, a complete append whose sync acknowledgement failed, and acknowledged
durability. The exclusive end is reported only after all physical writes
complete. Sync errors therefore retain a known end but make no durability
claim. No sync occurs after a write refusal; a successful empty logical record
still writes and syncs its FULL fragment header.
