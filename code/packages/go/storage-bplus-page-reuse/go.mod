module github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-reuse

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-reuse-plan v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-publish-commit v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-barrier-plan v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-timed-media v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-image-validation v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-references v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-search v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-capture v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-reuse-boundary v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-clear v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-layout v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-capture v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-recovery v0.0.0 // indirect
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
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-simulator => ../hdd-simulator
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device => ../hdd-sparse-block-device
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-timed-media => ../hdd-timed-media
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts => ../hdd-write-crash-cuts
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache => ../hdd-writeback-cache
	github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device => ../memory-block-device
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup => ../storage-bplus-catalog-lookup
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-device-validation => ../storage-bplus-device-validation
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-empty-right-leaf-capture => ../storage-bplus-empty-right-leaf-capture
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-empty-right-leaf-plan => ../storage-bplus-empty-right-leaf-plan
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-image-validation => ../storage-bplus-image-validation
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page => ../storage-bplus-internal-page
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page => ../storage-bplus-leaf-page
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-retirement-transaction => ../storage-bplus-leaf-retirement-transaction
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-references => ../storage-bplus-page-references
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-reuse-plan => ../storage-bplus-page-reuse-plan
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-search => ../storage-bplus-page-search
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal => ../storage-bplus-point-traversal
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page => ../storage-bplus-root-page
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record => ../storage-key-value-record
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io => ../storage-page-io
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout => ../storage-page-layout
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle => ../storage-page-lifecycle
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-capture => ../storage-page-ownership-capture
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell => ../storage-page-ownership-cell
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement => ../storage-page-ownership-placement
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-reuse-boundary => ../storage-page-reuse-boundary
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame => ../storage-record-frame
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page => ../storage-slotted-page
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
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot => ../storage-wal-page-slot
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit => ../storage-wal-prepare-commit
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-publish-commit => ../storage-wal-publish-commit
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-capture => ../storage-wal-ready-capture
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit => ../storage-wal-ready-commit
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record => ../storage-wal-record
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-recovery => ../storage-wal-recovery
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply => ../storage-wal-redo-apply
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan => ../storage-wal-redo-plan
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen => ../storage-wal-reopen
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation => ../storage-wal-reservation
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan => ../storage-wal-scan
)
