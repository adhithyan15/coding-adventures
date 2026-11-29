module github.com/adhithyan15/coding-adventures/code/packages/go/hdd-read-workload

go 1.26.1

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-dispatch-selection v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-timed-media v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-io-queue-state v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract => ../block-device-contract

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-dispatch-selection => ../hdd-dispatch-selection

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry => ../hdd-geometry

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing => ../hdd-seek-timing

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-timed-media => ../hdd-timed-media

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts => ../hdd-write-crash-cuts

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-io-queue-state => ../storage-io-queue-state
