# DB13e4b2 — Publish empty B+ leaf retirement through the Ready WAL

Commit the left sibling and parent images in one transaction. The
queried key selects the empty leaf's routing interval. A completed
retirement removes that leaf from the reachable tree and leaf chain.
[Validated capture](DB13e4b1-go-bplus-empty-right-capture.md) · [Ready commit](DB12d4-go-wal-ready-commit.md) · [Reopen](DB12d5-go-wal-reopen.md)

Add the Go package `storage-bplus-leaf-retirement-transaction`.

```go
type Result struct {
    Retired     bool
    RetiredPage int64
    Commit      storagewalreadycommit.Result
}

func Retire(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch, txID uint64, catalogID int64, key []byte) (Result, error)
```

Use the existing read-only capture and preserve its first typed
refusal with a zero result. Send its two exact images in left-then-parent
order into one Ready WAL commit with the supplied epoch and transaction
ID. The lower commit owns checkpoint admission and WAL validation.
Preserve its exact receipt and error, including the acknowledged log
receipt after a data failure. On a lower refusal, return a false
`Retired` flag and zero retired ID. On complete acknowledgement, set
`Retired` and report the original selected relative page ID.

Keep one serialized device interval across validation, capture and
publication. Keep the supplied query bytes stable through capture.
Reopen the durable image after an ambiguous result. The retired page
bytes remain intact. A later reclamation contract establishes the
protected references and reader lifetimes required for reuse.

Compare the original and retired tree at every write or barrier
interruption using a restarted device. Check both redo images and
their publication order, every reserved data and checkpoint byte,
the raw retired page, whole-tree admission, point lookups and the
ordered leaf chain. A complete durable commit replays both changes.
A clean interrupted transaction before commit preserves both old
images. Use the current strict damaged-tail refusal for a corrupted
WAL slot and verify zero recovery writes or flushes on that refusal.
Check repeated restart, stale epoch, Resetting, a global error outside
the selected route, a nonempty target and the leftmost edge.

Exercise both the preceding leftmost child and a preceding separator
child, including an empty last leaf. Run both lists, race, vet, guided
inputs and clean mutation controls that omit one of the two images or
claim a retired page on a lower commit refusal.

## Local verification

Commit `9a63a2cbe0c` matched 2,184 independent whole-device cut
images across two timed HDD fixtures. The byte model predicted 316
old trees, 876 committed retirements and 992 strict damaged-slot
refusals with zero recovery writes or flushes. It compared all 512
sectors before and after recovery. The retained suite repeats 1,092
physical sector cuts and validates a second reopen.

A separate memory-backed model matched exact WAL receipts and all
2,048 blocks across 408 write and barrier cuts with two restarts
each. Both lists reached 100% statement coverage. Race, vet, tidy,
emulated Linux/386, Windows/amd64 compilation, 100,000 guided inputs
and both named controls passed. Discovery added 47 expected
dependency edges while preserving all earlier graph rows and recipes.
