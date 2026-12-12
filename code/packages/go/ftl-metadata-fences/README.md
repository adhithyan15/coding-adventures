# ftl-metadata-fences (Go)

`ftl-metadata-fences` joins the immutable fixed metadata layout with the
allocation-retirement ledger. It observes which blocks belong to metadata and
which blocks must be excluded from data allocation. It does not own a device
or mutate either input.

```go
fences, err := ftlmetadatafences.ObserveFences(layout, ledger)
if err != nil {
	var conflict ftlmetadatafences.MetadataBlockExcluded
	if errors.As(err, &conflict) {
		fmt.Println("metadata reservation conflicts with block", conflict.Block)
	}
	return err
}
if fences.DataExcluded[block] {
	return ErrNoDataAllocation
}
```

The layout is queried first, then the ledger. Their page widths and block
counts must match. Metadata blocks are checked in physical order against the
ledger. A metadata block already factory-bad, draining, or retired returns a
`MetadataBlockExcluded` value that unwraps to `ErrMetadataBlockExcluded`.
Successful results contain a detached metadata mask and a detached union mask.
Refusals return a zero `Fences` value.

The independent model exhausts all 34,720 combinations of nonempty proper
metadata subsets and the four ledger statuses on geometries through five
blocks. Seeded tests check 2,048 additional compositions. Page-level
expansions are checked independently against both block masks. Tests also
cover incompatible geometries, conflict precedence, a fully fenced data
region, prior layouts after ledger changes, and result detachment.

## Verification

With Go 1.26.1 and `GOTOOLCHAIN=local`, run `sh BUILD`, then the fixed fuzz
campaign, QEMU Linux/386 execution, Windows cross-compilation, and the
clean-controlled mutation runner:

```sh
go test -run=^$ -fuzz=FuzzObserveFences -fuzztime=30000x -parallel=2
GOARCH=386 go test -exec=/path/to/qemu-i386 ./...
GOOS=windows GOARCH=amd64 go test -c -o /tmp/ftl-metadata-fences.test.exe
GO=/path/to/go python3 tools/check_mutations.py
```

Native Windows execution is not claimed.

On Go 1.26.1, `sh BUILD` passed with 100% statement coverage, race detection,
and `go vet`. The 10,000-execution fuzz campaign and all four clean-controlled
mutations passed. Linux/386 tests executed under QEMU. The Windows/amd64 test
binary cross-compiled successfully, and its direct command list executed on
Linux.
