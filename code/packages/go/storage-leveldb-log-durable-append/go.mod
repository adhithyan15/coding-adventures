module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records v0.0.0-00010101000000-000000000000
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at => ../storage-exact-write-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan => ../storage-leveldb-log-record-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly => ../storage-leveldb-log-reassembly

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment => ../storage-leveldb-log-fragment

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records => ../storage-leveldb-log-replay-records

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write => ../storage-leveldb-log-record-write
