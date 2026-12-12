# DB14c3b1 — Check concurrent clients on a Ready WAL

Record a concurrent single-key history through the real pager
and Ready WAL. Check the observations and the restarted value
against the bounded sequential model.
[Exclusive device interval](DB14c3a-go-exclusive-device-interval.md) · [Register history](DB14d2-go-register-history-checker.md)

Add the Go verification package `storage-wal-concurrent-history`.
Its test fixtures compose existing storage packages.

Initialize a Ready epoch with the real checkpoint initializer on
both the memory block device and the sparse timed HDD adapter.
Use one data page as the register. Encode absence as a zero page.
Encode a present value with its length and payload so a present
empty value survives a restart. Keep the fixture values within one
complete page. Use the device gate for each whole client operation.

Start at most seven client operations with the parallel worker
runner. Make at least two invocation intervals overlap using
channels. Assign a unique begin and end event around each gate
call. Read through the checked pager. Put and Delete commit one
whole-page image through the existing Ready WAL entry point, with
distinct transaction IDs in each batch. Check the exact commit
and replay receipts for every completed write.

After the workers return, restart from the durable image and read
the page once more. Append this read after all worker events. Admit
the completed history with the register checker and verify its
witness against the exact recorded observations. Scan the restarted
WAL and compare the admitted transaction IDs, physical ranks and
commit sequence with the writes that acknowledged. Test repeated
batches across varied orders, bytes and empty values.

Verify that a competing incorrect-epoch commit returns its exact
refusal and leaves no additional WAL record or data effect. Keep
ordinary post-effect failures for the recovery-specific fixture.
Use native race instrumentation, both build lists, tidy and 386.
Run a guided bounded workload and named controls that inject a stale
successful read or omit a durable write from the recorded history.
