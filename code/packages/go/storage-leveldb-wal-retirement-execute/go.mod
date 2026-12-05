module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-execute

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-cold-cleanup-plan v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-plan v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-plan => ../storage-leveldb-wal-retirement-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-cold-cleanup-plan => ../storage-leveldb-wal-cold-cleanup-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name => ../storage-leveldb-file-name

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key => ../storage-leveldb-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars => ../storage-leveldb-version-scalars

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog => ../storage-leveldb-wal-catalog

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed => ../storage-leveldb-length-prefixed

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint => ../storage-leveldb-varint

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit => ../storage-leveldb-version-edit

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry => ../storage-leveldb-version-edit-entry
