# storage-leveldb-durable-table-write

This package writes one opaque, already assembled table byte slice to a
canonical LevelDB `.ldb` basename. It uses a caller-held exclusive directory
interface and performs no path selection for the caller, table parsing,
VersionEdit publication, or entry cleanup.

`Write` checks a positive maximum byte limit, rejects empty or oversized input,
reserves one number from the caller's latest immutable cursor, and formats the
canonical basename. It then exclusively creates that name, performs one exact
`WriterAt` call at offset zero, syncs and closes the file, and syncs the
containing directory. The stage receipt distinguishes each attempt from the
last acknowledged boundary. An acquired file closes exactly once; a cleanup
close error cannot replace the first write or sync error.

After every create attempt, the returned cursor remains advanced and the entry
is conservatively considered possibly present. The package does not unlink an
uncertain file or release its number. The owner must serialize allocation and
adopt `Receipt.NextCursor` after an attempted create. A valid table structure
is a caller precondition; checked SST admission and durable VersionEdit
publication belong to later layers.
