# storage-leveldb-log-replay-records

This package models LevelDB logical-record recovery from physical fragments
that have already passed checksum and extent validation. `New` sets a logical
record byte limit. `Feed` accepts one fragment at its absolute offset and may
return a completed record together with a drop report for an older partial
record. Unknown physical types and bad-record notifications discard pending
bytes without implementing file reads or resynchronization.

`BadPhysical` reports the pending bytes when a record is active, including an
empty FIRST fragment. `End` silently abandons an incomplete record at EOF.
Calls on one `Replayer` must be serialized, and the value must not be copied
after use.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.
