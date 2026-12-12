# DB12d6b2c3 — Publish the planned WAL records and their witness

Append one admitted transaction and its adjacent witness to the
clean physical suffix. Report acknowledgement after each slot's
durability barrier. A later Ready wrapper can apply data using
the completed publication.
[Raw capture](DB12d6b2c2-go-wal-reservation-raw-pages.md) · [Mixed scan](DB12d6b2b2-go-wal-witness-scan.md) · [Witnessed plan](DB12d6b2c1-go-wal-witness-prepare.md)

Add the Go package `storage-wal-witness-publication`.

```go
type Result struct {
    AcknowledgedSlots int
    LastLSN           uint64
    LastAppend        storagewalappend.Receipt
    Published         storagewalwitnessprepare.Plan
}
func Publish(device blockdevicecontract.Device, log, data storagepagelayout.Layout, txID uint64,
    images []storagewalpreparecommit.PageImage) (Result, error)
```

Validate the log and data layouts first. Capture the entire
raw WAL reservation and scan it with the mixed scanner. Preserve
every lower refusal. On a damaged tail, return the exact
`DamagedTailError` with the tail page and cause. Plan against
the admitted prefix and preserve its error, including insufficient
physical slots.

Encode all proposed record pages in order, then the witness page,
at the captured slot width. Preserve codec errors before any writes.
Write each page once through the captured pager, starting at the
first vacant page. Flush after each complete page. Preserve the
first write or barrier error. Report the attempted page, short write
prefix, last attempted LSN and count of acknowledged slots with the
ordinary append receipt. A preflight refusal returns a zero result.
On complete acknowledgement, return the detached plan in Published.

The caller holds one stable serialized interval from initial
capture through completion. The operation writes the WAL region.
The later Ready wrapper owns data application. A physical barrier
can complete even when the acknowledgement is lost, so recovery
admits the durable image before another operation uses it.

Compare exact capture reads, wire images, physical ranks and
receipts on legacy and witnessed prefixes. Exercise a full or
damaged WAL, a zero-image commit, encoder precedence, and every before/after
write and flush failure on a restarted device. Check the final
lost acknowledgement after a durable witness and the visible
prefix at each earlier cut. Run both lists, race, vet, tidy, 386,
Go fuzz and clean controls for skipping the witness flush and
writing before allocating the entire transaction.
