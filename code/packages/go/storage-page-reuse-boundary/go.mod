module github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-reuse-boundary

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle => ../storage-page-lifecycle

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record => ../storage-wal-checkpoint-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame => ../storage-record-frame

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c
