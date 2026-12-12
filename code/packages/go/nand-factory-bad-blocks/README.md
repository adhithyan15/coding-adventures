# nand-factory-bad-blocks (Go)

`Profile` is an immutable table of factory-defective NAND blocks. Construction
validates bounded geometry, list size, block addresses and strict ascending
order, then owns a copy of the list. Reads validate configuration, block, page
and defect membership in that order. A permanent bad-block refusal is distinct
from a retryable attempt supplied by the companion schedule.

```go
profile, err := nandfactorybadblocks.New(4, 16, []int{1, 3})
if err != nil { panic(err) }
err = profile.CheckRead(1, 0) // ErrFactoryBadBlock
```

Runtime imports only the standard library. Local `nand-flash` and
`nand-read-fault-schedule` modules are used by test-only composition.

Run `sh BUILD` with Go 1.26.1 and `GOTOOLCHAIN=local`. Native tests exhaust
small defect masks and addresses, run seeded histories, validate the strict
shared vector against an independent model before replay, and compose permanent
fault precedence with real logical NAND reads. The fixture adapter requires
signed 32-bit address tokens and portable unsigned ordinals. It rejects
duplicate or aliased keys, invalid UTF-8, out-of-range values, excess depth and
inputs above 64 KiB.

`go test -fuzz=FuzzBadBlockFixture -fuzztime=45000x -parallel=1` and
`go test -fuzz=FuzzBadBlockHistories -fuzztime=110000x -parallel=1` run the
fixed coverage-guided campaigns. `python3 tools/check_mutations.py` replays a
clean control and four named disposable runtime mutations. Linux/386 execution
uses the same package test binary under QEMU. The Windows/amd64 test binary
compiled.

The exact runtime matched 283,340 independent profile decisions across 3,634
layouts, including detached list ownership and signed address edges. An
independent 13-command trace matched five actual NAND reads, exact payloads,
and unchanged media bytes, markers, and counts. It checked precedence when
a permanent fault and a scheduled retry coincide and checked expiry when a
healthy read reaches a scheduled ordinal at a different address. The
independent model also matched all eight canonical declared outcomes.

The final Linux run reached 100% statement coverage. Native race and vet,
the two campaigns totaling 155,000 inputs, and the four named mutation
controls passed. Native Windows execution remains pending.
