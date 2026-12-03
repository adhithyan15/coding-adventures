module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-stream-read

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at => ../storage-exact-read-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor => ../storage-leveldb-log-block-cursor

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block => ../storage-leveldb-log-read-block

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly => ../storage-leveldb-log-reassembly

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment => ../storage-leveldb-log-fragment

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c
