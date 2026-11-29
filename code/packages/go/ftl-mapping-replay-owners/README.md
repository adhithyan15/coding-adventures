# ftl-mapping-replay-owners (Go)

This package applies validated durable mapping records to an immutable set of
current logical owners. It retains each current owner's physical page,
publication sequence, and completed erase generation. It does not inspect
terminal media; recovery performs that qualification separately.

`New` uses the page-map geometry limits. `Apply` checks configuration, then
forwards codec and sequence admission. Exact duplicates return the original
state and duplicate outcome without reapplying owner semantics. New records
check logical and physical bounds, prior publication identity, and then the
record-specific owner rule. Refusals return the original state and zero
outcome. `LookupOwner` returns scalar values, and `Owners` returns a detached
snapshot sorted by logical address.

`ReplayMappingProjection` rebuilds the same owner set from mapping records
filtered out of an accepted mixed journal. It validates each record with the
existing codec, requires increasing original mapping ranks while allowing gaps,
and shares the same private owner transition as `Apply`. This preserves a
publication at global rank 3 when rank 2 belonged to an erase intent.

## Projection verification

The projection suite checks ranks 1 and 3 followed by a loss that names rank 3,
codec-before-order and geometry precedence, repeated and descending ranks,
owner conflicts, sorted detached output, 259 finite slices, and 4,096 seeded
histories. The guided fixture is bounded to 256 bytes per execution. Run it with:

```sh
go test -run=^$ -fuzz=FuzzReplayMappingProjection -fuzztime=100000x -parallel=1
```

## Verification

With Go 1.26.1 and `GOTOOLCHAIN=local`:

```sh
sh BUILD
go test -run=^$ -fuzz=FuzzReplayOwnerHistories -fuzztime=30000x -parallel=2
GO=/path/to/go python3 tools/check_mutations.py
GOARCH=386 go test -exec=/path/to/qemu-i386 ./...
GOOS=windows GOARCH=amd64 go test -c -o /tmp/ftl-mapping-replay-owners.test.exe
```

The native tests compare against an independent map model. They cover codec and
sequence precedence, exact duplicate behavior, publish/replacement/loss,
physical reuse after loss, refusal atomicity, and detached sorted observations.
The bounded suite enumerates histories of length zero through four. Fixed-seed
and coverage-guided histories exercise the same transition oracle. The projection
suite adds 259 finite slices and 4,096 seeded histories; its guided campaign
passed 100,000 executions with a 256-byte input cap. Overall package statement
coverage is 96.3%. All seven clean-controlled mutations failed at their named
assertions.

## Validation evidence

With Go 1.26.1 and `GOTOOLCHAIN=local`, `sh BUILD` passed with 96.3% statement
coverage, race detection, and `go vet`. The exhaustive suite compared 43,210
history transitions. Seed `0xDB05E3B1` checked 6,144 steps (530 accepted, 602
duplicates, and 5,012 refusals). `FuzzReplayOwnerHistories` passed 30,000
inputs. The four original and three projection-specific clean-controlled mutants
failed at their named assertions. Linux/386 tests passed under QEMU, and the
Windows/amd64 test binary cross-compiled. Native Windows execution was not
performed.

`ReplayMappingSuffix` validates an ascending checkpoint owner set, then applies
strictly later mapping projection records while preserving each owner’s original
publication sequence. Its result is a detached ascending snapshot. Mixed metadata
ranks may be absent from the mapping projection because erase intents occupy them.
