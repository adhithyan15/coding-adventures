module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-cold-cleanup-plan

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog v0.0.0
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name => ../storage-leveldb-file-name

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog => ../storage-leveldb-wal-catalog
