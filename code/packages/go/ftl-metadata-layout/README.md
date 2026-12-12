# ftl-metadata-layout (Go)

`ftl-metadata-layout` describes a small fixed set of physical NAND blocks
reserved for metadata. It does not own a device or alter any media. A layout
copies its sorted block list, and each query returns a fresh allocation mask.

```go
layout, err := ftlmetadatalayout.New(8, 4, []int64{0, 3})
if err != nil {
	return err
}
reserved, err := layout.Contains(3)
if err != nil {
	return err
}
blockWidth, excludedBlocks, err := layout.BlockFence()
if err != nil {
	return err
}
excludedPages, err := layout.PageFence()
```

Construction requires at least two blocks, at least one page per block, and
no more than 128 physical pages. One through `blockCount-1` metadata blocks
must be supplied in strictly increasing order. Geometry is checked before
metadata count and elements. Signed addresses are checked before indexing.
The zero value refuses queries with `ErrUnconfigured`. Both returned masks
are detached, and `PageFence` expands each metadata block into exactly one
consecutive run of page bits.

The implementation has no runtime dependencies. Tests compare all small
nonempty proper reservations and bounded geometries with a separate mask
model, check signed limits and ownership, and use deterministic generated
cases plus bounded Go fuzz targets.

## Verification

With Go 1.26.1 and `GOTOOLCHAIN=local`, run:

```sh
sh BUILD
go test -run=^$ -fuzz=FuzzLayoutMasks -fuzztime=30000x -parallel=2
GOARCH=386 go test -exec=/path/to/qemu-i386 ./...
GOOS=windows GOARCH=amd64 go test -c -o /tmp/ftl-metadata-layout.test.exe
```

The native test suite also checks race detection and `go vet`. Native Windows
execution is not claimed.

On Go 1.26.1, `sh BUILD` passed with 100% statement coverage, race detection,
and `go vet`. The retained model checks 494 nonempty proper reservations over
two through eight blocks and all 517 valid block/page-width geometry pairs
under the 128-page limit. A seeded 2,048-layout campaign passed. The fuzz
target passed 10,000 executions. All three named mutations failed at their
intended assertions. Linux/386 tests executed under QEMU, and the Windows/amd64
test binary cross-compiled successfully. The Windows command list was also
executed on Linux.
