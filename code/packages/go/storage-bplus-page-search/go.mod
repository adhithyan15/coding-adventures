module github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-search

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page => ../storage-bplus-internal-page

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page => ../storage-bplus-leaf-page

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record => ../storage-key-value-record

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout => ../storage-page-layout

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page => ../storage-slotted-page

replace github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract => ../block-device-contract
