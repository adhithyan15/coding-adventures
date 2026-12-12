# ftl-mapping-replay-sequence (Go)

This package admits already-framed mapping records in one durable stream. It
depends on the local scalar record codec for the first validation step, then
tracks only the most recently accepted record. It does not apply publications
or losses to a logical-to-physical page map.

The zero value of `Cursor` is an empty stream. `Admit` returns a new cursor and
one nonzero success kind (`Accepted` or `Duplicate`). An exact repeat of the
last record is a duplicate without cursor movement. Different valid content at
the current sequence returns `ErrConflict`; a lower sequence returns
`ErrOlder`; a skipped next rank returns `ErrGap`. Codec errors retain their
original identity and take precedence over these sequence decisions. All
refusals return the original cursor and a zero outcome. `Last` returns a scalar
copy, so cursors can be retained as immutable branch points.

The sequence is a `uint64`, but its successor is computed only when the stored
rank is below the maximum. A cursor at the maximum still recognizes an exact
duplicate and older records without wrapping.

## Verification

From this module directory with Go 1.26.1 and `GOTOOLCHAIN=local`:

```sh
sh BUILD
go test -run=^$ -fuzz=FuzzAdmitHistories -fuzztime=30000x -parallel=2
GO=/path/to/go python3 tools/check_mutations.py
GOARCH=386 go test -exec=/path/to/qemu-i386 ./...
GOOS=windows GOARCH=amd64 go test -c -o /tmp/ftl-mapping-replay-sequence.test.exe
```

The retained test model exhausts command histories of length zero through four
(18,056 transitions), then checks fixed-seed histories, codec precedence,
conflict/duplicate/older/gap outcomes, maximum rank behavior, and predecessor
cursor retention. The clean mutation runner requires each source mutant to fail
its named assertion.

## Validation evidence

With Go 1.26.1 and `GOTOOLCHAIN=local`, `sh BUILD` passed with 100% statement
coverage, race detection, and `go vet`. The exhaustive model checked 18,056
transitions. Seed `0xDB05E3A` checked 8,192 steps (759 accepted, 1,031
duplicates, 6,402 refusals) across 256 histories. `FuzzAdmitHistories` passed
30,000 inputs. All four clean-controlled mutations failed at their named
assertions. Linux/386 tests passed under QEMU, and a Windows/amd64 test binary
cross-compiled. Native Windows execution was not performed.
