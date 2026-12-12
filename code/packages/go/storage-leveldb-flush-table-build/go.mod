module github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-flush-table-build

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-seal-input v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-merge-frozen-runs v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-read-table v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-assemble v0.0.0
)

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/skip-list v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-data-file-open v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-batch-commit v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-wal-writer v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-physical-fault v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-stream v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-batch-apply v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-lower-bound v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-bounded-block-read v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-data-extents v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-search v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-data-block v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-directory v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-index v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer v0.0.0 // indirect
	github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index v0.0.0 // indirect
)

replace github.com/adhithyan15/coding-adventures/code/packages/go/skip-list => ../skip-list

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at => ../storage-exact-read-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at => ../storage-exact-write-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-data-file-open => ../storage-leveldb-data-file-open

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-batch-commit => ../storage-leveldb-durable-batch-commit

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name => ../storage-leveldb-file-name

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-wal-writer => ../storage-leveldb-held-wal-writer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key => ../storage-leveldb-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed => ../storage-leveldb-length-prefixed

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor => ../storage-leveldb-log-block-cursor

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append => ../storage-leveldb-log-durable-append

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment => ../storage-leveldb-log-fragment

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block => ../storage-leveldb-log-read-block

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly => ../storage-leveldb-log-reassembly

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan => ../storage-leveldb-log-record-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write => ../storage-leveldb-log-record-write

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-physical-fault => ../storage-leveldb-log-replay-physical-fault

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records => ../storage-leveldb-log-replay-records

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-stream => ../storage-leveldb-log-replay-stream

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span => ../storage-leveldb-sequence-span

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint => ../storage-leveldb-varint

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-batch-apply => ../storage-leveldb-wal-batch-apply

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog => ../storage-leveldb-wal-catalog

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery => ../storage-leveldb-wal-catalog-recovery

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery => ../storage-leveldb-wal-file-recovery

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-seal-input => ../storage-leveldb-wal-seal-input

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore => ../storage-leveldb-wal-tail-restore

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch => ../storage-leveldb-write-batch

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key => ../storage-lsm-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-merge-frozen-runs => ../storage-lsm-merge-frozen-runs

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable => ../storage-lsm-versioned-memtable

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent => ../storage-sst-block-extent

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle => ../storage-sst-block-handle

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-lower-bound => ../storage-sst-block-lower-bound

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer => ../storage-sst-block-trailer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-bounded-block-read => ../storage-sst-bounded-block-read

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-data-extents => ../storage-sst-data-extents

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-search => ../storage-sst-index-search

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-data-block => ../storage-sst-open-data-block

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-directory => ../storage-sst-open-directory

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-index => ../storage-sst-open-index

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-read-table => ../storage-sst-read-table

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block => ../storage-sst-restart-block

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-assemble => ../storage-sst-table-assemble

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory => ../storage-sst-table-directory

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer => ../storage-sst-table-footer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index => ../storage-sst-table-index

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-coverage => ../storage-sst-index-coverage
