module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-linux-directory

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-rotation-plan v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name => ../storage-leveldb-file-name

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation => ../storage-leveldb-file-number-reservation

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key => ../storage-leveldb-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory => ../storage-leveldb-retained-directory

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare => ../storage-leveldb-wal-prepare

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-rotation-plan => ../storage-leveldb-wal-rotation-plan
