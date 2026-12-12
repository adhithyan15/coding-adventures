# Run the full Go test suite without test-result cache reuse

The Go build-tool BUILD test command now adds only `-count=1`:
`go test -timeout=15m -count=1 ./... -v`. It keeps the existing timeout,
package set, verbosity, build command, compiler cache, and all assertions while
forcing repository integration tests that read files outside the Go module root
to execute against current inputs.

A local source-pinned A/B observation found 48.5%, 45.9%, and 44.6% lower wall
time for the fresh-run variant, but the final four arms ran under a different
whole-environment digest from the initial pair. The first pair met the screen;
the remaining pairs are corroborating observations, not a single-environment
six-arm claim. Details and the exact parity evidence are in
`code/specs/KILN-S21-go-test-cache-boundary.md`; these timings do not claim
Windows or current-main performance.
