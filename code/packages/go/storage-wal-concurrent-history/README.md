# storage-wal-concurrent-history

This verification package records concurrent single-key client operations over
the checked page pager and Ready WAL. Its tests initialize both the in-memory
block device and the sparse timed HDD, force overlapping invocation intervals
with channels, and compare observed reads with the bounded register-history
model.

Each batch restarts the durable device, checks the final page value and the
exact WAL record sequence, and confirms that invalid checkpoint epochs leave
the device untouched. The fixture keeps absent values distinct from present
empty byte strings and verifies detached commit and scan results.

`FuzzReadyWALClientHistories` generates bounded real worker batches on memory
media, varies the restart boundary and operation order, replays the observed
gate order independently, and checks it with the exhaustive register model.
`FuzzRegisterHistoryFixture` remains a separate model-only target. A table of
timed-HDD cuts covers WAL write/barrier and data write/barrier boundaries with
two cold opens per resulting image.
