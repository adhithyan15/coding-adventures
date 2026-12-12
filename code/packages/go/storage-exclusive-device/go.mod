module github.com/adhithyan15/coding-adventures/code/packages/go/storage-exclusive-device

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-block-device v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-parallel-workers v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state v0.0.0 // indirect
)

replace (
	github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract => ../block-device-contract
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-block-device => ../hdd-block-device
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts => ../hdd-write-crash-cuts
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache => ../hdd-writeback-cache
	github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device => ../memory-block-device
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io => ../storage-page-io
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout => ../storage-page-layout
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-parallel-workers => ../storage-parallel-workers
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state => ../storage-schedule-state
)
