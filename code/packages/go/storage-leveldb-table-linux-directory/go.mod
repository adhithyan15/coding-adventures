module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-linux-directory

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-table-write v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-table-write => ../storage-leveldb-durable-table-write

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name => ../storage-leveldb-file-name

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory => ../storage-leveldb-retained-directory

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at => ../storage-exact-write-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation => ../storage-leveldb-file-number-reservation
