module github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-index

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-data-extents v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-directory v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at => ../storage-exact-read-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent => ../storage-sst-block-extent

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle => ../storage-sst-block-handle

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer => ../storage-sst-block-trailer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-data-extents => ../storage-sst-data-extents

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-directory => ../storage-sst-open-directory

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory => ../storage-sst-table-directory

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index => ../storage-sst-table-index

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block => ../storage-sst-restart-block

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer => ../storage-sst-table-footer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c
