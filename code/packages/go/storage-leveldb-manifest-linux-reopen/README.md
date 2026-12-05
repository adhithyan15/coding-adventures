# storage-leveldb-manifest-linux-reopen

This package opens the exact CURRENT-selected MANIFEST through a caller-held
retained directory identity. It reads CURRENT through a bounded read-only
descriptor, then opens only that pointer's regular manifest file for read-write
and composes checked recovery with tail repair.

The caller must already hold the database lease and serialize access to the
retained directory and returned file. `Open` does not acquire a lease, modify
CURRENT, or close the retained directory. It returns the selected pointer,
semantic snapshot, and caller-owned manifest descriptor only after repair and
sync succeed; failures close acquired file descriptors and withhold the
snapshot and file.
