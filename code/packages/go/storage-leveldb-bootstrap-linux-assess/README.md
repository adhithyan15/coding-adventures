# storage-leveldb-bootstrap-linux-assess

This package reads one bounded bootstrap namespace snapshot under the Linux
LevelDB `LOCK` lease, then delegates classification to the pure
`storage-leveldb-bootstrap-assess` package. It borrows the supplied `os.Root`
only during `AssessRoot` and returns detached projection data. `Begin` instead
retains an independent root, directory descriptor, and the same lease across
successive `Session.Snapshot` calls. Session copies share one lifecycle; Close
serializes with Snapshot and releases the lease after closing held resources.

`Session.Snapshot` returns a detached pure snapshot only for a recognized
projection. Foreign names, nonregular or oversized files, and any other
unrecognized evidence return a zero snapshot with `ErrUnrecognized` while the
lease remains held. A closed session returns `ErrSessionClosed`. This keeps an
external pure planner from accidentally treating incomplete observations as
an admitted projection.

The reader holds an independent root and directory descriptor, stops listing
after six entries, opens only the four known bootstrap basenames, rejects final
symlinks without following them, checks `(device,inode)` across no-follow stat
and descriptor stat, and reads at most one byte beyond the canonical file size.
An oversized or nonregular reserved file is reported as
`ProjectionUnrecognized`; syscall failures are returned unchanged, except an
identity mismatch returns `ErrEntryChanged`.

It may create only the conventional `LOCK` entry while acquiring the lease. It
never creates, changes, renames, or deletes bootstrap data. The caller must
keep the lock namespace stable and coordinate other owners through this lock.
On unsupported platforms it returns the directory-lock package's
`ErrUnsupported` without namespace effects.
