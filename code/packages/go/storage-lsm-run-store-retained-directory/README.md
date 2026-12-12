# storage-lsm-run-store-retained-directory

This adapter implements `storage-lsm-run-store.Backend` using an already
retained `storage-leveldb-retained-directory.Directory`. It borrows that
directory and never opens, syncs, or closes it.

`New` accepts a caller-issued nonzero namespace token. The caller gives one
private token to one Store and must not reuse it while any prior run basename
may remain. The adapter generates `.lsmrun-<16-digit-token>-<16-digit-id>.tmp`
names from that token and the Store's positive monotonic ID. It accepts no
caller-provided path or basename. The caller must serialize cooperating owners
under its database lease so a foreign process cannot replace an owned basename
between store admission and cleanup.

Exclusive create uses mode 0600. A confirmed create returns `CreateCreated`;
`fs.ErrExist`, a closed directory owner, or the lower unsupported-platform
refusal is `CreateNoEffect`; other create errors are `CreateUnknown`.
Non-nil lower handles transfer to the Store even when returned with an error.
Read opens an existing no-follow regular file and reports its descriptor size.
Remove unlinks only the exact generated basename and does not sync the
directory. Keep the retained Directory open until explicit Store cleanup has
completed. The adapter does not enumerate namespaces or discover/remove crash
orphans. Unsupported systems inherit the lower retained-directory refusal.
