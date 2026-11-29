# Go WAL witness recovery plan

`Admit` converts one complete captured WAL reservation into an owned redo
plan. It first applies the strict mixed legacy/witness scan and the existing
whole-plan transaction and image checks. A single nonzero damaged Commit page
may be reconstructed only when its immediately following physical page is a
valid witness for the sole transaction active before that page. Recovery then
scans and validates the complete substituted reservation before returning.

The returned `Records` contain ordinary records in their physical order;
`LastLSN` includes a trailing witness rank. `Reconstructed` identifies the
synthetic Commit only in the narrow recovery case. Every refusal returns a
zero `Plan`, and captured page slices and bytes remain caller-owned and
unchanged.

Run `go test -count=1 ./... -cover`, `go test -race -count=1 ./...`, and
`go vet ./...`. `go test -run '^$' -fuzz '^FuzzAdmitCapturedPages$' -fuzztime=100000x -parallel 1` runs bounded coverage-guided page input.
