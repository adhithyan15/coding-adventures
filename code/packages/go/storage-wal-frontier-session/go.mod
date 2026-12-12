module github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-session

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exclusive-device v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-commit v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-epoch-advance v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-recovery v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-clear v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-layout v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit v0.0.0-00010101000000-000000000000 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-admission v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-append-admission v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-publication v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-clear v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-quorum v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reconcile v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reopen v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-resetting v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-publish-commit v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-recovery v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan v0.0.0 // indirect
)

replace (
	github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract => ../block-device-contract
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-barrier-plan => ../hdd-barrier-plan
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-block-device => ../hdd-block-device
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry => ../hdd-geometry
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing => ../hdd-seek-timing
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device => ../hdd-sparse-block-device
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-timed-media => ../hdd-timed-media
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts => ../hdd-write-crash-cuts
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache => ../hdd-writeback-cache
	github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device => ../memory-block-device
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exclusive-device => ../storage-exclusive-device
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io => ../storage-page-io
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout => ../storage-page-layout
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-parallel-workers => ../storage-parallel-workers
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame => ../storage-record-frame
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state => ../storage-schedule-state
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append => ../storage-wal-append
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance => ../storage-wal-checkpoint-advance
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture => ../storage-wal-checkpoint-capture
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-clear => ../storage-wal-checkpoint-clear
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-layout => ../storage-wal-checkpoint-layout
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication => ../storage-wal-checkpoint-publication
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record => ../storage-wal-checkpoint-record
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection => ../storage-wal-checkpoint-selection
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot => ../storage-wal-checkpoint-slot
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit => ../storage-wal-commit
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout => ../storage-wal-data-layout
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-admission => ../storage-wal-frontier-admission
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-append-admission => ../storage-wal-frontier-append-admission
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-publication => ../storage-wal-frontier-bank-publication
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection => ../storage-wal-frontier-bank-selection
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture => ../storage-wal-frontier-capture
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-clear => ../storage-wal-frontier-clear
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-commit => ../storage-wal-frontier-commit
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-epoch-advance => ../storage-wal-frontier-epoch-advance
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix => ../storage-wal-frontier-prefix
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-quorum => ../storage-wal-frontier-quorum
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reconcile => ../storage-wal-frontier-reconcile
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record => ../storage-wal-frontier-record
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-recovery => ../storage-wal-frontier-recovery
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reopen => ../storage-wal-frontier-reopen
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-resetting => ../storage-wal-frontier-resetting
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot => ../storage-wal-page-slot
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit => ../storage-wal-prepare-commit
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-publish-commit => ../storage-wal-publish-commit
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit => ../storage-wal-ready-commit
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record => ../storage-wal-record
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-recovery => ../storage-wal-recovery
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply => ../storage-wal-redo-apply
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan => ../storage-wal-redo-plan
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation => ../storage-wal-reservation
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan => ../storage-wal-scan
)
