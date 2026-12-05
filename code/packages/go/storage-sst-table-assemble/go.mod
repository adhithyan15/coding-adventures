module github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-assemble

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer v0.0.0
)

require github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index v0.0.0 // indirect

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/skip-list v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-lower-bound v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-bounded-block-read v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-data-extents v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-coverage v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-search v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-data-block v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-directory v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-index v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-read-table v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/skip-list => ../skip-list

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at => ../storage-exact-read-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key => ../storage-leveldb-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key => ../storage-lsm-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable => ../storage-lsm-versioned-memtable

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent => ../storage-sst-block-extent

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle => ../storage-sst-block-handle

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-lower-bound => ../storage-sst-block-lower-bound

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer => ../storage-sst-block-trailer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-bounded-block-read => ../storage-sst-bounded-block-read

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-data-extents => ../storage-sst-data-extents

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-coverage => ../storage-sst-index-coverage

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-search => ../storage-sst-index-search

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-data-block => ../storage-sst-open-data-block

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-directory => ../storage-sst-open-directory

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-index => ../storage-sst-open-index

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-read-table => ../storage-sst-read-table

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block => ../storage-sst-restart-block

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory => ../storage-sst-table-directory

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer => ../storage-sst-table-footer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index => ../storage-sst-table-index
