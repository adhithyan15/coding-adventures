# ftl-mapping-record-page (Go)

`ftl-mapping-record-page` places one `ftl-mapping-record` frame on an isolated
53-byte NAND page. Bytes 0 through 51 hold the exact portable record frame.
Byte 52 is an explicit zero commit marker. The package composes the local
record codec with the deterministic `nand-page-program-cuts` model and adds no
other runtime dependency.

`EncodeSlot(record)` returns the complete 53-byte programming payload without
changing device state. Its first 52 bytes are exactly the codec frame and its
last byte is zero. Refusals preserve the codec's typed validation order and
return an all-zero array. `Program` uses this same function before applying a
cut, so callers can inspect the precise requested bytes independently.

```go
next, err := ftlmappingrecordpage.Program(
    nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53)},
    record,
    nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia},
)
if err != nil {
    return err
}
decoded, state, err := ftlmappingrecordpage.Inspect(next.State)
```

`InspectEnvelope` performs the physical classification first. It reports
`Erased` for a cleared marker and all-erased bytes, `Spent` for a programmed
page whose terminal byte is `0xff`, and `Committed` when its terminal byte is
zero. It returns frame bytes only for `Committed`; it does not inspect frame
format or checksum. Other terminal values return `ErrCommitMarker`. The frame
result is a detached fixed array.

`Inspect` keeps the mapping-record API: it calls `InspectEnvelope` and decodes
only the committed frame. Thus committed mapping records retain the old decode
errors and zero-record result; erased, spent and marker errors keep their old
state and error behavior. Invalid page shape and lower page-program refusals
also keep the lower layer's typed errors. Codec refusals from `Program` remain
ordered before page checks.

The terminal byte is written last by the ascending-prefix profile. A strict
prefix from zero through 52 is therefore spent even when the encoded record
prefix already matches all record bytes that would appear in a complete page.
In particular, Publish sequence 406 has a CRC whose final byte is already
`0xff`; its 51-byte cut contains the full valid frame but remains `Spent`.
`AfterMedia` commits without acknowledging the caller, while `Complete` both
commits and acknowledges.

The independent page oracle exhausts all 56 cuts for both portable record
examples, including repeated inspections and reprogram refusals. Tests also
cover the sequence-406 prefix, malformed page states, marker and CRC errors,
validation precedence, caller ownership, bounded command histories, and raw
page fuzzing. The slot encoder is compared against the admitted frame codec
over a bounded signed-field grid and direct record-field fuzzing. Its retained
tests also compare complete slots against completed programs.

## Verification

Run from this module directory with Go 1.26.1 and `GOTOOLCHAIN=local`:

```sh
sh BUILD
go test -run=^$ -fuzz=FuzzInspectArbitraryPage -fuzztime=30000x -parallel=2
go test -run=^$ -fuzz=FuzzInspectEnvelope -fuzztime=100000x -parallel=1
go test -run=^$ -fuzz=FuzzPageCommandHistory -fuzztime=30000x -parallel=2
go test -run=^$ -fuzz=FuzzEncodeSlot -fuzztime=30000x -parallel=2
GO=/path/to/go python3 tools/check_mutations.py
GOARCH=386 go test -exec=/path/to/qemu-i386 ./...
GOOS=windows GOARCH=amd64 go test -c -o /tmp/ftl-mapping-record-page.test.exe
```

The clean-controlled mutation tool proves that a nonzero encoded marker,
altered encoded frame bytes, omitting the marker from the program payload,
early marker writes, treating the CRC-identical sequence-406 prefix as visible,
and acknowledgement after `AfterMedia` each fail a named native assertion.
The new envelope mutation proves that exposing a complete frame before its
terminal commit byte fails the strict-prefix assertion.
The envelope tests also compare `Inspect` with the pre-refactor mapping model,
apply every real program cut to a mapping frame and the pinned FTLE frame, and
prove that a 52-byte full-frame prefix remains `Spent` until byte 52 commits.

## Validation evidence

With Go 1.26.1 and `GOTOOLCHAIN=local`, `sh BUILD` passed with 100% statement
coverage, race detection, and `go vet`. The independent native page model
checked all 56 cuts for both portable records (112 transitions), the 53 strict
prefixes, repeat inspection, and spent/committed reprogram refusals. The
encoder field grid checked 1,296 records. Seed `0xDB05E2A` checked 8,192
commands across 256 histories, with 662 accepted programs and 7,530 typed
refusals. Raw-page, command-history, and slot-encoder fuzz each passed 30,000
inputs. All seven clean-controlled mutations failed at their intended
assertions. Tests executed under Linux/386 QEMU, and a Windows/amd64 test binary
cross-compiled. Native Windows execution was not performed.

The envelope extension also passed its all-terminal-byte classification grid,
all 112 mapping/FTLE page-cut transitions, 100,000 `FuzzInspectEnvelope`
executions, and its clean-controlled early-exposure mutation. The retained
mapping API matched its pre-refactor model across the same marker grid.
