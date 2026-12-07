module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-read

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at => ../storage-exact-read-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer => ../storage-leveldb-current-pointer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name => ../storage-leveldb-file-name
