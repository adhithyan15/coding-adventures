# ftl-metadata-slot-reader (Go)

`ftl-metadata-slot-reader` observes one selected metadata page from a
caller-supplied `nand-block-erase-cuts.Block`. It composes the exact mapping
record page classifier with a read-fault profile and the physical block's
erase generation. The runtime owns no device or persistent state.

```go
observation, err := ftlmetadataslotreader.ObserveSlot(
    detachedBlock,
    faultProfile,
    blockIndex,
    pageIndex,
)
if err != nil {
    return err
}
if observation.State == ftlmappingrecordpage.Committed {
    replay(observation.Record, observation.CompletedErases)
}
```

Validation checks profile configuration, signed block bounds, signed page
bounds, and readability before checking the supplied block width. It then
checks the portable erase-count bound, refuses incomplete erase evidence, and
classifies only the requested page. A successful value carries the exact
block, page and completed-erase generation with an `Erased`, `Spent`, or
`Committed` state. Only committed slots carry a record. Refusals return a zero
observation and preserve the caller's block and profile values.

The tests use an independent status/order/page oracle. They cover unavailable
blocks containing valid records, malformed unselected siblings, malformed
selected pages, signed address extremes, maximum geometry and erase count,
prefix erasure that leaves a valid suffix marker hidden by `IncompleteErase`,
lost acknowledgement after physical completion, and a new record at the same
coordinates in the next erase generation.

## Verification

Run from this module directory with Go 1.26.1 and `GOTOOLCHAIN=local`:

```sh
sh BUILD
go test -run=^$ -fuzz=FuzzObserveSlotRawBlock -fuzztime=30000x -parallel=2
go test -run=^$ -fuzz=FuzzObserveSlotHistory -fuzztime=30000x -parallel=2
GO=/path/to/go python3 tools/check_mutations.py
GOARCH=386 go test -exec=/path/to/qemu-i386 ./...
GOOS=windows GOARCH=amd64 go test -c -o /tmp/ftl-metadata-slot-reader.test.exe
```

Seed `0xDB05E2B1` compares 2,048 generated observations. Clean-controlled
mutations verify that unreadable valid metadata, incomplete erase evidence,
selected-page indexing, and erase-generation limits each fail a named test.

With Go 1.26.1 and `GOTOOLCHAIN=local`, both native command lists passed with
100% statement coverage, race detection, and `go vet`. The seeded run checked
2,048 observations against the independent oracle, with 905 accepted results
and 1,143 typed refusals. Raw-block fuzz and repeated-read history fuzz each
passed 30,000 inputs. All four clean-controlled mutations failed at their
intended assertions. Tests executed under Linux/386 QEMU and a Windows/amd64
test binary cross-compiled. Native Windows execution was not performed.
