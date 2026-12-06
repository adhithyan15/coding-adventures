# storage-leveldb-log-replay-stream

This package reads a stable `io.ReaderAt` one physical LevelDB block at a time,
then feeds checksum-qualified fragments to bounded logical-record replay. It
returns detached complete records and optionally reports physical corruption
or discarded logical bytes. Reports preserve physical-before-logical ordering
when one failed block drops an active record.

Torn final fragments and ordinary EOF end replay quietly. Reserved zero slots
skip the rest of their block without a physical report. The reader does not
perform compatibility resynchronization or interpret manifests.

`New` starts at byte zero. `NewAt` opens the containing block for a requested
byte position, rounds requests in the last five bytes to the next block, and
resynchronizes through eligible continuation fragments. Reports use their
physical trigger offset and are filtered by the consumed byte span at the
requested floor.

Calls must be serialized. Keep the reader value in place after first use and do
not reenter it from the reporting callback. The underlying file view must stay
stable for the duration of the replay.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.
