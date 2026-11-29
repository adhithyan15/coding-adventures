# nand-read-fault-schedule (Go)

Provides an immutable ordinal schedule for one-shot retryable NAND read
faults. An admitted read consumes one attempt. An exact event match returns
`Retryable`, so the caller skips its media read; a nonmatching address at the
same ordinal returns `PassThrough` and expires the event. Invalid addresses
and the attempt ceiling refuse without consuming an attempt.

```go
schedule, err := nandreadfaultschedule.New(2, 4, []nandreadfaultschedule.Event{
    {Attempt: 2, Block: 0, Page: 1},
})
if err != nil { panic(err) }
next, decision, err := schedule.Advance(0, 1) // PassThrough at attempt 1
next, decision, err = next.Advance(0, 1)      // Retryable at attempt 2
```

Configuration is copied at construction, successors share only private
immutable events, and callers serialize their own media reads. Runtime imports
only the standard library. `nand-flash` is a local test-only dependency used by
the composition test.

Run `sh BUILD` with Go 1.26.1 and `GOTOOLCHAIN=local`. Tests enumerate bounded
histories against a separate event-map oracle, replay the strict shared vector,
exercise the exact safe ordinal limit and maximum event count, and compose
retry/pass decisions with preprogrammed logical NAND. The canonical fixture is
validated against the event-map oracle before any runtime replay; corrupted but
well-typed expected outcomes are rejected at that model gate. Native tests reach
100% statement coverage. Fixed campaigns passed 45,000 fixture inputs and
110,000 generated histories; `python3 tools/check_mutations.py` keeps the clean
control and four named source mutations reproducible. Linux/386 can be exercised
with `GOARCH=386 go test -c` and an available i386 emulator. The fixed
campaigns can be repeated with `go test -fuzz=FuzzReadFaultFixture
-fuzztime=45000x -parallel=1` and `go test -fuzz=FuzzReadFaultHistories
-fuzztime=110000x -parallel=1`.

The JSON adapter is test-only and rejects duplicate or noncanonical keys,
invalid token kinds, out-of-range values, invalid UTF-8, excessive depth and
inputs larger than 64 KiB before model validation and runtime replay. The
fixture uses exact signed 32-bit addresses and portable unsigned ordinals.
An independent check admitted both signed extrema and rejected the adjacent
overflows for block and page on amd64 and emulated Linux/386.

The independent event-map model matched 788,800 comparisons across 162,128
histories, all 11 declared fixture results, and input detachment and branching
from predecessors. The exact revision passed native race and vet, the Linux/386
suite under QEMU, and Windows/amd64 test-binary compilation. Native Windows
execution remains pending.
