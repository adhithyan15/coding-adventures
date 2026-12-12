# storage-leveldb-flush-table-build

Builds a detached SSTable from the complete frozen runs in one
`storage-leveldb-wal-seal-input.Input`. The merged cursor preserves the input
run order for exact internal-key ties, and the same one-shot stream supplies
the assembler and the exact smallest/largest internal-key bounds.

`Build` retains every version and tombstone up to the captured sequence
cutoff. A nonempty result contains complete SST bytes, the assembler receipt,
and copied bounds suitable for a later VersionEdit. An empty sealed input
still passes through the assembler's limit and cutoff admission, then returns
no file, bounds, or table receipt. The internal assembler's canonical empty
table bytes are discarded.

The input's run slice must remain stable during the synchronous call. Frozen
runs themselves are immutable. Errors return a zero result and preserve the
underlying merge or assembly error. This package performs no filesystem,
allocator, or publication effects.

Run `sh BUILD` for coverage, race, vet, fuzz, and mutation checks. The Windows
recipe compiles and runs the same portable checks.
