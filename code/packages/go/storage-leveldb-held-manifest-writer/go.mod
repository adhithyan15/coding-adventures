module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-manifest-writer

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append => ../storage-leveldb-log-durable-append

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit => ../storage-leveldb-version-edit

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan => ../storage-leveldb-log-record-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write => ../storage-leveldb-log-record-write

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment => ../storage-leveldb-log-fragment

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records => ../storage-leveldb-log-replay-records

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at => ../storage-exact-write-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry => ../storage-leveldb-version-edit-entry

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed => ../storage-leveldb-length-prefixed

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint => ../storage-leveldb-varint

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly => ../storage-leveldb-log-reassembly
