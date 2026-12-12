# storage-wal-frontier-resetting

`Prepare` installs the zero-rank frontier for a new epoch only while the
selected durable checkpoint is Resetting and every WAL page is zero. It reads
all checkpoint and log pages before writing, then rewrites all four frontier
pages in order with one barrier per page. The report retains the selected
checkpoint and exact acknowledged copy prefix so a caller can restart and
retry the same preparation safely.

The caller holds one stable durable device view through epoch advance and does
not interleave unrelated pending device writes.
