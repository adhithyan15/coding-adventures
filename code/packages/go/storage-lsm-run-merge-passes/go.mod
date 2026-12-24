module github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-merge-passes

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-batch v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-batch-schedule v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-store v0.0.0
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-batch => ../storage-lsm-run-batch

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-batch-schedule => ../storage-lsm-run-batch-schedule

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-store => ../storage-lsm-run-store

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/skip-list v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-entry-source-merge v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key => ../storage-lsm-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run => ../storage-lsm-ordered-run

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable => ../storage-lsm-versioned-memtable

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-entry-source-merge => ../storage-lsm-entry-source-merge

replace github.com/adhithyan15/coding-adventures/code/packages/go/skip-list => ../skip-list

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at => ../storage-exact-read-at
