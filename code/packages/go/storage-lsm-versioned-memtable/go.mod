module github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/skip-list v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key v0.0.0
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/skip-list => ../skip-list

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key => ../storage-lsm-internal-key
