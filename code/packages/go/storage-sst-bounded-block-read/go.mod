module github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-bounded-block-read

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent => ../storage-sst-block-extent

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at => ../storage-exact-read-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle => ../storage-sst-block-handle

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer => ../storage-sst-block-trailer
