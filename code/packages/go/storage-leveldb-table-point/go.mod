module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block v0.0.0
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key => ../storage-leveldb-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block => ../storage-sst-restart-block
