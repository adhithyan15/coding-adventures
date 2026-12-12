# Go storage page ownership capture

`Capture` uses the placement package to resolve a managed page ID to one
relative ownership-cell page. It opens the supplied data layout, reads only
that cell, and decodes the lifecycle state against the original managed page
ID. Placement, pager, read, width, cell-identity, and lifecycle errors retain
their exact lower identities; every refusal returns a zero snapshot.

`CaptureFrom` applies the same placement and cell validation through a caller-supplied stable page reader; a nil callback returns `ErrCellReader` after placement admission. The device adapter retains pager admission before the cell read.

The operation is read-only. The caller serializes its device interval if it
needs the returned cell state to remain current for a later transition.

Run `go test -count=1 ./... -cover`, `go test -race -count=1 ./...`, and
`go vet ./...`. `go test -run '^$' -fuzz '^FuzzCaptureOwnershipCell$' -fuzztime=100000x -parallel 1` runs bounded raw-cell inputs.

`CaptureFrom` requires the callback to return exactly the configured data page width; a different width returns the ownership codec `ErrWidth` after placement and callback-error precedence.
