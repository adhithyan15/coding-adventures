# DB13e4b3b3b3c — Publish the B+ retirement with its ownership record

Publish the admitted empty-right-leaf retirement through the legacy page WAL.
A recovered transaction pairs the left sibling and parent replacements with
the retirement of the exact page generation.
[Three-image plan](DB13e4b3b3b3b-go-bplus-owned-retirement-plan.md)

Add the Go package `storage-bplus-owned-retirement-commit`.

```go
type Result struct {
    Checkpoint  storagewalcheckpointrecord.Record
    Commit      storagewalcommit.Result
    Retired     bool
    RetiredPage int64
    Ownership   storagepagelifecycle.State
}

func Retire(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, request storagebplusownedretirementplan.Request) (Result, error)
```

The caller holds the serialized device and tree interval from initial capture
through publication and any necessary recovery. Accept the original request
and prepare the three images internally. A failed preparation returns its
exact error and the zero result before any write or flush.

After a successful plan, set the result checkpoint from the plan. Append the
five admitted records in order with legacy `storage-wal-append.Append`.
Keep the existing WAL commit receipt semantics, including the exact last
attempted LSN, append receipt and acknowledged record count. Store the
detached committed records only after all five barriers acknowledge. Preserve
the underlying error from every failed append. The first failed append ends
the call before any data write.

After the commit barrier acknowledges, apply the three images through
`storage-wal-redo-apply.Replay`. Preserve its exact receipt and error.
Return `Retired`, the retired page ID and its new ownership state only
after all data image barriers acknowledge. On any error these retirement
fields are zero. A device may persist a step before reporting failure.
After an interrupted publication, run legacy recovery from the current
checkpoint before making decisions from the tree or attempting another write.

Check both leaf positions and more than one pre-existing valid WAL length.
Compare the complete raw transaction, data images, retirement identity,
and commit-rank binding to an independent encoder. Cross reads, writes,
barriers and partial-block persistence on real simulated HDD media. Reopen
and classify each persisted-prefix cut using exact WAL bytes. For a clean
prefix without the commit, recovery preserves the old tree and ownership.
With a complete commit, recovery produces the complete three-image state.
For a torn slot, legacy reopen returns its typed damaged-tail refusal with
no data effects. The original tree and ownership remain on media. Durable
tail repair belongs to DB12d6. Repeat successful recovery to check idempotence. Verify exact partial receipts,
withheld success fields and a no-write preflight. Run both test lists, race,
vet, tidy, emulated 386, guided inputs and controls for replay before the
commit barrier and premature success.
