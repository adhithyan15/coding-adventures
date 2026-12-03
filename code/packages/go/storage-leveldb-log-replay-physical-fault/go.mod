module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-physical-fault

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor => ../storage-leveldb-log-block-cursor

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment => ../storage-leveldb-log-fragment
