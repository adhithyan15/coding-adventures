# DB05d2a — Permanently exclude NAND blocks from allocation

A factory defect is present before the first allocation. In-service
retirement begins by keeping the block out of future allocation and
then moving its readable live pages. Counters from
[DB05d1](DB05d1-ftl-erase-budget.md) establish erasure eligibility.
Retirement is a separate decision and can be required with an erase
budget of zero.

Implement an immutable Go ledger in
`code/packages/go/ftl-allocation-retirement`. The runtime uses the
standard library. DB05d2b will connect it to controller operations and
DB05d2c will account for irrecoverable logical values.

## Scope and operations

```go
type Status uint8

const (
    Available Status = iota
    FactoryBad
    Draining
    Retired
)

type Occupancy struct {
    LivePages     int64
    ReservedPages int64
}

func New(physicalPages, pagesPerBlock int64, factoryBad []int64) (Ledger, error)
func (ledger Ledger) Status(block int64) (Status, error)
func (ledger Ledger) BeginRetirement(block int64) (Ledger, error)
func (ledger Ledger) CompleteRetirement(block int64, occupancy Occupancy) (Ledger, error)
func (ledger Ledger) ExcludedPages() ([]bool, error)
```

Admit 2–128 physical pages. The block width lies in
`1..physicalPages` and divides the total. Bad block indices are
zero-based, distinct and strictly increasing. Check geometry first,
then list length against the number of blocks, then each index's
range and order. Return the zero ledger on a constructor refusal.
Use `ErrGeometry`, `ErrTooManyFactoryBad`, `ErrBlock` and
`ErrFactoryBadOrder`. All blocks can be factory-bad. Construction
owns its block statuses and leaves the caller's list unchanged.

The zero ledger is unconfigured. All methods return
`ErrUnconfigured` first. Block methods validate the block next.
Refused transitions return their predecessor unchanged.
`BeginRetirement` turns `Available` into `Draining`.
Retrying on `Draining` or `Retired` succeeds unchanged.
`FactoryBad` returns `ErrFactoryBad`.

Completion consumes an occupancy claim derived from the current page
map. Check live pages in `0..pagesPerBlock`, reserved pages in
`0..1` and their sum at most `pagesPerBlock`. Invalid occupancy
returns `ErrOccupancy`. Factory-bad returns `ErrFactoryBad` and
available returns `ErrNotDraining`. A draining or already retired
block with nonzero occupancy returns `ErrBlockOccupied`. Completion
with zero occupancy changes draining to retired. Repeating that
completion succeeds unchanged. One block's retirement never changes
another block's status.

`ExcludedPages` returns a detached physical-page-order mask.
Every page in a factory-bad, draining or retired block is excluded.
An observed media erase or page-map release never reopens those
slots. Draining alone leaves existing logical mappings readable.
A false mask entry only means the block can be considered by the
allocator. Free, stale and reserved status still belongs to the map.

## Composition and proof

Use the reviewed DB04c2 factory defect profile at `5d505347628`
and the admitted DB05c2a page map in tests. Check factory masks,
the lowest available page, an all-excluded allocation refusal,
remaining live mappings, release of erase extents, detached
outputs and retries against a persistent predecessor. Check that
an exhausted but readable victim can enter draining without an
erase. Controller-wide copy and erase decisions belong to DB05d2b.

Exhaust bounded reachable state graphs with two and three blocks and
include simultaneous draining, invalid occupancy and retries. Check
maximum geometry and invalid lengths and indices. Define a strict
shared vector with explicit masks, statuses and typed outcomes.
Verify declarations against an independent model before replay.
Run native coverage, race and vet, separate fixed fixture and history
fuzz campaigns, emulated Linux/386 and a Windows/amd64 compile.
Demonstrate clean-controlled witnesses for a one-page mask error,
reopening a retired page, allowing live data at completion, and
changing a predecessor.
