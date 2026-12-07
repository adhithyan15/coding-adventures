module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-batch-apply

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/skip-list v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span => ../storage-leveldb-sequence-span

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch => ../storage-leveldb-write-batch

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key => ../storage-lsm-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable => ../storage-lsm-versioned-memtable

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key => ../storage-leveldb-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed => ../storage-leveldb-length-prefixed

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint => ../storage-leveldb-varint

replace github.com/adhithyan15/coding-adventures/code/packages/go/skip-list => ../skip-list
