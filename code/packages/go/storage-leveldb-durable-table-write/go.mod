module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-table-write

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation v0.0.0
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at => ../storage-exact-write-at
replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name => ../storage-leveldb-file-name
replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation => ../storage-leveldb-file-number-reservation
