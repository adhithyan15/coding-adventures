# DB04c1 — Schedule one-shot NAND read faults

Use a deterministic schedule to teach why a controller can retry a read
without treating an interrupted attempt as missing data. Start with a
pure decision package. A caller applies the decision to a NAND device of
the same geometry. Permanent unreadability and block retirement follow
in separate slices.

## State and operations

Store a list of at most 4,096 events, the completed read-attempt ordinal,
and the NAND block and page bounds. Each event specifies one exact
attempt ordinal, block and page. Ordinals are strictly increasing in
the input list and start at one. The maximum ordinal is
`9007199254740991`. The schedule starts at attempt zero.

```go
type Event struct {
    Attempt uint64
    Block   int
    Page    int
}

type Decision uint8

const (
    PassThrough Decision = iota
    Retryable
)

func New(blocks, pagesPerBlock int, events []Event) (Schedule, error)
func (s Schedule) Advance(block, page int) (Schedule, Decision, error)
func (s Schedule) Attempt() uint64
```

Construction validates 1–1,024 blocks and 1–256 pages per block.
Check geometry before the event cap, then validate each event in
list order. Within an event, check its positive, portable and strictly
increasing ordinal, then block, then page. Expose stable Go sentinel
errors `ErrGeometry`, `ErrTooManyEvents`, `ErrEventAttempt`,
`ErrBlock`, and `ErrPage`. Construction copies the event slice. An empty
or nil list is a valid schedule with no injected faults.

A zero-value schedule refuses with `ErrUnconfigured`. Otherwise
`Advance` checks block, then page, then exact ordinal headroom.
An exhausted schedule refuses with `ErrAttemptLimit`. Refusals
return the predecessor, a zero decision and the typed error.
They consume no attempt or event.

Every admitted read attempt advances the ordinal once. If the new
ordinal and both address fields match the event, return `Retryable`.
The caller returns no page bytes for that attempt and must not call
the device read. Otherwise return `PassThrough`. The caller reads the
address from its device and obtains the device's owning bytes. A
different address at a scheduled ordinal consumes that ordinal and
expires the event. A retry is a fresh read attempt. A pair of explicitly
scheduled consecutive events can therefore fail two attempts.
These rules track command order independently of an HDD timing model.

Successors share only private immutable schedule configuration.
A caller can branch from any predecessor. There is no change to NAND
bytes, program markers or erase counts as a result of the scheduling
decision. Reads of the zero-value schedule's attempt return zero.

## Portable trace

Each trace declares `blocks`, `pages_per_block`, `events`, and `reads`.
An event has `attempt`, `block` and `page`. A read has `block`,
`page`, and `expected`. An expected result always records the
post-command `attempt`. It also carries one of `decision` with
`pass_through` or `retryable`, or `error` with `invalid_block`,
`invalid_page` or `attempt_limit`. The fixture's block and page
coordinates are exact signed 32-bit integers from `-2147483648` through
`2147483647`. Geometry declarations must satisfy the constructor bounds,
and ordinal declarations are exact unsigned integers through the portable
maximum. The same fixture input has the same admission result on 32-bit
and 64-bit hosts. An absent read decision is distinct from an admitted
`pass_through`.
The canonical vector starts schedules at zero. Near-limit tests seed an
attempt only through package-local fixtures.

## Dependency and verification

Implement in `code/packages/go/nand-read-fault-schedule` with the
standard library. Use the independently admitted Go logical NAND port
from `beec98ff314` only in composition tests. Its `nand_flash.go`
SHA-256 is
`2ed2ac4e93d4fa7321ca2477f14305d278ebbbcb0f8252ea24e2a0e70d0785fe`.
The tests can assume the admitted read address order, detached data,
accepted program semantics and read-only state transition. Retain
ownership of the device in the test and serialize its operations.

- Enumerate small schedules, addresses, invalid requests and read
  histories against a separate event-map oracle. Check the exact
  portable ceiling and extra request, the maximum event count,
  passed wrong-address events, adjacent events and predecessor branches.
- Run a common seeded trace on the admitted NAND port. Preprogram
  distinct exact bytes, verify retryable attempts return no bytes and
  invoke no media read, and check subsequent successful reads and
  complete device snapshots. Test detached bytes and caller event
  mutation.
- Add a portable shared `nand-read-fault-schedule.json` vector with
  schema `coding-adventures.database-media.nand-read-fault-schedule.v1`.
  Bound test inputs to 64 KiB and depth 32. Reject ambiguous tokens,
  duplicate fields and out-of-range numbers. Compare declarations
  against a separate model, then replay model-accepted cases against
  the runtime.
- Run native coverage, race and vet, 45,000 fixture and 110,000
  generated-history fuzz inputs, and Linux/386 emulation. Run distinct
  mutation controls for invalid-request advancement, wrong-address
  matching and expiry, and accepting an attempt beyond the ceiling.
  Confirm each clean witness passed first.
