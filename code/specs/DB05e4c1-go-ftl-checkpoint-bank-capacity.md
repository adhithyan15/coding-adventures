# DB05e4c1 — Reserve checkpoint pages and log capacity within two NAND banks

A protected Go FTL metadata page currently holds 52 content bytes and
a separate commit marker. Size a complete checkpoint and its next
log suffix before attempting any media command. Keep the two banks on
different erase blocks so publishing or reclaiming one leaves the
other bank's authority available.
[Checkpoint frame](DB05e4b5-go-ftl-checkpoint-frame.md) · [Metadata reservations](DB05e2b2a-ftl-metadata-layout.md)

Add Go `ftl-metadata-checkpoint-layout` with a pure layout planner.

```go
type Bank uint8
const (
    BankA Bank = iota
    BankB
)
type Slot struct { Block, Page int64 }
type Reservation struct {
    Fragments []Slot
    Authority Slot
    Suffix []Slot
}
type Layout struct { /* private fields */ }

func New(metadata ftlmetadatalayout.Layout, bankA, bankB []int64) (Layout, error)
func (layout Layout) Reserve(bank Bank, frameBytes, suffixSlots int64) (Reservation, error)
```

First admit the lower metadata layout through its existing `BlockFence`
operation. Each bank has a nonempty, strictly ascending block list.
Every bank block must be in geometry and reserved for metadata. The
two lists form a disjoint partition of the reserved blocks. Refuse a
repeated block before reporting any missing metadata assignment. Copy
the lists and retain the admitted number of pages per block.

For reservation, reject an unconfigured layout, invalid bank,
out-of-range FTLC frame size or negative suffix count in that order.
Use the codec's minimum and maximum encoded sizes. Take the ceiling of
frame bytes divided by 52 for fragments. Add one authority slot and
the requested suffix slots. Reject insufficient space before making
any output slices, including requests at the signed integer limit.
Enumerate the bank in ascending block and page order. Assign fragments
first, then the authority and then the reserved suffix. Return zero
reservation on refusal. Returned arrays are detached from each other
and from earlier calls. The other bank's coordinates stay outside the
reservation even if that bank has more free space.

The next item qualifies actual erased pages and publication. This
planner supplies physical coordinates and a capacity decision. The
largest 1,220-byte frame needs 24 fragments and one authority page.
Every additional suffix record needs its own slot at this page width.

Enumerate all partitions of small reserved layouts and compare both
banks, their exact coordinates and their refusal precedence against
an independent model. Cross fragmented block assignments, exhausted
and exact capacity, size boundaries, signed extrema and detached
results. Run both build lists, race, vet, tidy, 386, guided inputs and
named controls for dropping the authority reservation and accepting
overlapping banks.
