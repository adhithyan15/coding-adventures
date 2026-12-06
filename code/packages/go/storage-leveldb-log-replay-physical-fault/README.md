# storage-leveldb-log-replay-physical-fault

This pure package maps an exact replay-cursor error and its observed block
coordinates to the corresponding LevelDB 1.23 recovery action. It validates
block alignment, observed extent, signed end, and failing offset before
classifying the error. It performs no file reads or logical-record updates.
Short final observations classified as EOF retain their trailing byte count in
`DropBytes`. Full-block checksum and length faults instead request a report
for the remaining observed bytes. Impossible cursor-error/geometry pairs
return `ErrUnexpectedFault`.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.
