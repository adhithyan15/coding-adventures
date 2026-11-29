module github.com/adhithyan15/coding-adventures/code/packages/go/hdd-dispatch-selection

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-io-queue-state v0.0.0
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry => ../hdd-geometry

replace github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing => ../hdd-seek-timing

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-io-queue-state => ../storage-io-queue-state

replace github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract => ../block-device-contract
