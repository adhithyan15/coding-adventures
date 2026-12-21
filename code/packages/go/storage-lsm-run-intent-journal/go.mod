module github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-journal

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-stream v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-codec v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-replay v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-physical-fault v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-ownership-model v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at => ../storage-exact-read-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append => ../storage-leveldb-log-durable-append

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan => ../storage-leveldb-log-record-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-stream => ../storage-leveldb-log-replay-stream

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-codec => ../storage-lsm-run-intent-codec

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-replay => ../storage-lsm-run-intent-replay

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write => ../storage-leveldb-log-record-write

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment => ../storage-leveldb-log-fragment

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at => ../storage-exact-write-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor => ../storage-leveldb-log-block-cursor

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block => ../storage-leveldb-log-read-block

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-physical-fault => ../storage-leveldb-log-replay-physical-fault

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records => ../storage-leveldb-log-replay-records

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly => ../storage-leveldb-log-reassembly

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame => ../storage-record-frame

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-ownership-model => ../storage-lsm-run-ownership-model
