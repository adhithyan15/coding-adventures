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

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-directory-recovery

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-set => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-live-table-set

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-recovered-point => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-recovered-point

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-wal-file-recovery

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-point => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-wal-point

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-writable-wal-open => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-writable-wal-open

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-writable-wal-recovery => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-writable-wal-recovery

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-wal-writer => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-held-wal-writer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-log-durable-append

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-wal-tail-restore

replace github.com/adhithyan15/coding-adventures/code/packages/go/skip-list => ../skip-list

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c => ../storage-crc32c

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at => ../storage-exact-read-at

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-data-file-open => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-data-file-open

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-file-name

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-file-version

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-held-version-recovery

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key => ../storage-leveldb-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-length-prefixed

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-level-files

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-log-block-cursor

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-log-fragment

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-log-read-block

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-log-reassembly

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-physical-fault => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-log-replay-physical-fault

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-log-replay-records

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-stream => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-log-replay-stream

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-sequence-span

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-varint

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-write-batch

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key => ../storage-lsm-internal-key

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-recovery => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-current-recovery

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-table-catalog

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-wal-catalog

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-wal-catalog-recovery

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-batch-commit => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-durable-batch-commit

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-point => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-live-table-point

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-table-point

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-log-record-write

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-point => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-version-point

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-current-pointer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-open => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-manifest-open

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-replay => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-manifest-replay

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-recovery => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-version-recovery

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-version-edit

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-batch-apply => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-wal-batch-apply

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-log-record-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block => ../storage-sst-restart-block

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-coverage => ../storage-sst-index-coverage

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-read-table => ../storage-sst-read-table

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-point-file-selection => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-point-file-selection

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-read => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-current-read

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-compaction-pointers => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-compaction-pointers

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-apply => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-version-apply

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-file-edit => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-version-file-edit

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-version-scalars

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-version-edit-entry

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-open => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-live-table-open

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-file-range

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable => ../storage-lsm-versioned-memtable

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-exact-write-at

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

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory => ../storage-sst-table-directory

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer => ../storage-sst-table-footer

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index => ../storage-sst-table-index

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-directory-lock

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-publish => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-bootstrap-publish

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-directory => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-bootstrap-linux-directory

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-bootstrap-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-retry => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-bootstrap-linux-retry

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-assess => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-bootstrap-linux-assess

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-retry-execute => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-bootstrap-retry-execute

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-assess => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-bootstrap-assess

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-retry-plan => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-bootstrap-retry-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-file-number-reservation

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-rotation-plan => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-wal-rotation-plan

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-wal-prepare

replace github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-linux-directory => /workspace/coding-adventures/.codex/worktrees/db-go-sstable-restart-metadata/code/packages/go/storage-leveldb-wal-linux-directory
