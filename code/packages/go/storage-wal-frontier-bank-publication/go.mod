module github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-publication

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reconcile v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-barrier-plan v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-timed-media v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-layout v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-quorum v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract => ../block-device-contract

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io => ../storage-page-io

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout => ../storage-page-layout

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture => ../storage-wal-frontier-capture

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-quorum => ../storage-wal-frontier-quorum

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record => ../storage-wal-frontier-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry => ../hdd-geometry

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device => ../hdd-sparse-block-device

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts => ../hdd-write-crash-cuts

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache => ../hdd-writeback-cache

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-layout => ../storage-wal-checkpoint-layout

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout => ../storage-wal-data-layout

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame => ../storage-record-frame

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record => ../storage-wal-checkpoint-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-barrier-plan => ../hdd-barrier-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-timed-media => ../hdd-timed-media

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot => ../storage-wal-page-slot

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation => ../storage-wal-reservation

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing => ../hdd-seek-timing

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record => ../storage-wal-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan => ../storage-wal-scan

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-block-device => ../hdd-block-device

replace github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device => ../memory-block-device

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection => ../storage-wal-frontier-bank-selection

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reconcile => ../storage-wal-frontier-reconcile
