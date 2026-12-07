module github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent => ../storage-sst-block-extent

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle => ../storage-sst-block-handle

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer => ../storage-sst-block-trailer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer => ../storage-sst-table-footer
