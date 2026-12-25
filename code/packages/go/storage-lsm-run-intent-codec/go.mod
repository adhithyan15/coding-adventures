module github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-codec

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-replay v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-ownership-model v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-ownership-model => ../storage-lsm-run-ownership-model

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-replay => ../storage-lsm-run-intent-replay

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame => ../storage-record-frame
