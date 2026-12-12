# ftl-allocation-retirement (Go)

An immutable ledger that permanently excludes factory-bad, draining, and
retired NAND blocks from future allocation. Retirement is separate from erase
eligibility: a readable victim can enter draining even when its erase budget is
exhausted. Completing retirement requires an explicit empty occupancy claim.

```go
ledger, err := ftlallocationretirement.New(8, 2, []int64{0})
if err != nil {
    panic(err)
}
ledger, err = ledger.BeginRetirement(1)
if err != nil {
    panic(err)
}
mask, err := ledger.ExcludedPages() // pages 0-1 and 2-3 excluded
pagesPerBlock, blockMask, err := ledger.BlockFence() // width 2, blocks 0-1 fenced
```

The runtime uses only the Go standard library. Every accepted transition
returns a new value and refused transitions return their predecessor. Masks
are fresh slices. `BlockFence` returns the configured pages-per-block width
and detached physical-block-order mask using the same status rule as
`ExcludedPages`. Expanding every true block entry across its width reproduces
the page mask exactly. Test-only composition uses the admitted factory
profile, page map, and erase-budget modules.

## Verification

`sh BUILD` runs uncached tests with coverage, race tests, and `go vet` using
Go 1.26 with `GOTOOLCHAIN=local`. The retained tests include the following:

- 80 reachable two- and three-block status states and 1,344 exhaustive
  begin/completion transitions, checking both block and page masks at each
  state.
- Three strict shared-fixture cases with 19 commands, validated completely
  against an independent model before runtime replay.
- 5,000 seeded model-first history commands and exact factory/page-map/erase
  budget composition checks.
- `FuzzParseAllocationRetirementFixture` at 45,000 inputs and
  `FuzzAllocationRetirementHistories` at 110,000 inputs, both with one worker.
- Seven scratch-only source mutations, each rejected by its named assertion,
  including block status coverage, width reporting, and expansion order.
- Exact maximum geometry and signed occupancy boundaries. Native coverage is
  96.1% of statements. The runtime import list is only `[errors]`.

The Linux/386 test binary ran under QEMU and passed. Windows/amd64 test-binary
cross-compilation passed. The Windows BUILD front is provided for native use.

Independent review compared 255,102 persistent transitions over 64,674
layouts, including 70,988 typed refusals. It checked all 19 portable
declarations, every status and physical-page mask, signed bounds, and
ownership of input, output and predecessor states. The source's three
uncovered statements are fallback responses to unknown status values.
