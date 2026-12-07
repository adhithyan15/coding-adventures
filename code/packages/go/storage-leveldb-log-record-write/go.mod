module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at => ../storage-exact-write-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment => ../storage-leveldb-log-fragment

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan => ../storage-leveldb-log-record-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c
