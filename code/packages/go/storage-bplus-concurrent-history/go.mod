module github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-concurrent-history

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-transaction v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-write-plan v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-client-history-order v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exclusive-device v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-parallel-workers v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-register-history v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-barrier-plan v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-timed-media v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-split v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-upsert v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-search v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-clear v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-layout v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit v0.0.0-00010101000000-000000000000 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-publish-commit v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-recovery v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract => ../block-device-contract

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry => ../hdd-geometry

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device => ../hdd-sparse-block-device

replace github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device => ../memory-block-device

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup => ../storage-bplus-catalog-lookup

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page => ../storage-bplus-leaf-page

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page => ../storage-bplus-root-page

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-transaction => ../storage-bplus-root-transaction

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-write-plan => ../storage-bplus-root-write-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-client-history-order => ../storage-client-history-order

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exclusive-device => ../storage-exclusive-device

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io => ../storage-page-io

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout => ../storage-page-layout

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-parallel-workers => ../storage-parallel-workers

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-register-history => ../storage-register-history

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication => ../storage-wal-checkpoint-publication

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record => ../storage-wal-checkpoint-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record => ../storage-wal-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply => ../storage-wal-redo-apply

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen => ../storage-wal-reopen

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation => ../storage-wal-reservation

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan => ../storage-wal-scan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page => ../storage-bplus-internal-page

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-timed-media => ../hdd-timed-media

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit => ../storage-wal-ready-commit

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-search => ../storage-bplus-page-search

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot => ../storage-wal-checkpoint-slot

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-publish-commit => ../storage-wal-publish-commit

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-upsert => ../storage-bplus-leaf-upsert

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame => ../storage-record-frame

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance => ../storage-wal-checkpoint-advance

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record => ../storage-key-value-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-clear => ../storage-wal-checkpoint-clear

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-barrier-plan => ../hdd-barrier-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-block-device => ../hdd-block-device

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache => ../hdd-writeback-cache

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing => ../hdd-seek-timing

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-recovery => ../storage-wal-recovery

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state => ../storage-schedule-state

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture => ../storage-wal-checkpoint-capture

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit => ../storage-wal-commit

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-simulator => ../hdd-simulator

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout => ../storage-wal-data-layout

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-split => ../storage-bplus-leaf-split

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts => ../hdd-write-crash-cuts

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page => ../storage-slotted-page

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal => ../storage-bplus-point-traversal

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-layout => ../storage-wal-checkpoint-layout

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit => ../storage-wal-prepare-commit

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append => ../storage-wal-append

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot => ../storage-wal-page-slot

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection => ../storage-wal-checkpoint-selection

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan => ../storage-wal-redo-plan
