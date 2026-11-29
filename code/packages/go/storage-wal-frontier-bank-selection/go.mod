module github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection

go 1.26

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record v0.0.0

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record => ../storage-wal-frontier-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame => ../storage-record-frame

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c
