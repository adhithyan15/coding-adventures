# DB12d6c8a — Admit a reconciled frontier for a new WAL append

Check the available log slots before admitting a new transaction.
A valid transaction left after the protected rank still belongs
to the interrupted attempt and needs recovery before another append.
[Ready frontier admission](DB12d6c6c-go-wal-frontier-admission.md) · [Ready frontier reopen](DB12d6c7c-go-reopen-ready-wal-frontier.md)

Add the Go package `storage-wal-frontier-append-admission`.

```go
func Capture(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout) (storagewalfrontieradmission.Snapshot, error)
```

The caller holds a stable exclusive interval on the durable
device view across admission and later append. Capture the
Ready checkpoint, frontier and protected redo plan through the
existing admission operation. Preserve its first error.

Require four agreeing frontier copies. A dissenting selection
returns `storagewalfrontierbankpublication.ErrReconcileRequired`
before reading the suffix. Open the log pager and preserve its
error. Read each page strictly after the protected rank in
ascending physical order. Require every byte of each page to be
zero. Return `ErrUnclearedSuffix` for an occupied or damaged slot.
Wrap this and any lower page-read refusal in the existing
`storagewalfrontierprefix.SlotError` with its zero-based page
and exact cause. Stop at the first failure.

Return a zero snapshot on refusal. Success returns the exact
admitted snapshot, including its detached redo plan. A full
protected reservation succeeds with no suffix reads. The later
append decides whether the proposed transaction fits. Perform
no writes or barriers and read no data pages.

Verify interrupted transactions with valid and malformed
suffix pages, unavailable banks, first bad byte, and exact read
and width refusal offsets. Recover a dirty suffix on timed HDD,
restart, then admit the cleared suffix with the same rank.
Run both lists, race, vet, tidy, 386, guided inputs, and named
controls for accepting a complete unauthorized suffix transaction
or reading beyond the first refused slot.
