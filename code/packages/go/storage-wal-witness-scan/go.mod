module github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-scan

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-entry v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan => ../storage-wal-scan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-entry => ../storage-wal-witness-entry

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page => ../storage-wal-witness-page

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness => ../storage-wal-commit-witness

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record => ../storage-wal-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot => ../storage-wal-page-slot

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame => ../storage-record-frame

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c
