# DB05e2b2a — Reserve a fixed flash metadata region

Define a small immutable geometry for the blocks that store mapping
records and future checkpoints. Keep at least one block available to
data in this layout. A metadata block's reservation prevents data
allocation while its contents are inspected or recovered.
[Metadata slot reader](DB05e2b1-ftl-metadata-slot-reader.md) · [Allocation ledger](DB05d2a-ftl-allocation-retirement.md)

```go
func New(blockCount, pagesPerBlock int64, metadataBlocks []int64) (Layout, error)
func (layout Layout) Contains(block int64) (bool, error)
func (layout Layout) BlockFence() (pagesPerBlock int64, excluded []bool, err error)
func (layout Layout) PageFence() ([]bool, error)
```

Create `ftl-metadata-layout` in Go. Validate the geometry first. There
must be two or more blocks and one or more pages per block, with at
most 128 physical pages total. Guard before multiplying signed counts.
Then require 1 through `blockCount-1` metadata assignments. Validate
each assignment in source order for bounds and strict increase.
Use `ErrGeometry`, `ErrMetadataCount`, `ErrBlock`, and
`ErrMetadataOrder` for these refusals, with a zero layout.

A configured layout owns its assignments and dimensions. `Contains`
reports the reserved bit for one block. A valid block index can be
narrowed after checking signed bounds. `BlockFence` returns the width
and a detached mask in physical block order. `PageFence` expands it to
a detached mask in ascending physical-page order. Each true block
contributes exactly `pagesPerBlock` consecutive true entries. All
queries on the zero layout return `ErrUnconfigured` with zero values.
Returned masks can be modified without affecting later observations.

Enumerate all nonempty proper subsets for small block geometries.
Check exact width and physical order across the full 128-page bound,
zero state, invalid element and ordering precedence, signed extremes,
input and mask ownership, and correctness after repeated queries. Use
seeded and guided fuzz, both command lists, race, vet, architecture
checks, and clean-controlled mutation witnesses.

The next slice pairs the layout with the allocation ledger and an
actual device. Its combined masks and factory-bad checks will govern
allocation and metadata placement. This slice supplies the fixed
geometry and observes only its reservation bits.

## Go verification

The independent client matched 4,052 small subset and width combinations
and all 517 valid geometries through the 128-page maximum. It checked
signed input and error order and altered returned masks and original
assignment lists to verify detachment. The exact runtime SHA-256 is
`e0b540a29ffbcba6edb03e28ccad7583eaf0c8a721e5f7c1a337127cab0007be`.

Native tests ran 494 small proper subsets, 517 geometry pairs and
2,048 seeded layouts. Both command lists passed on Linux with 100%
statement coverage, race and vet. The owner fuzz campaign passed
100,000 inputs and all three clean-controlled mutation assertions
failed on their modified versions. Linux/386 tests passed in QEMU and
the Windows/amd64 test binary compiled. Native Windows execution remains
pending.

The exact emitted Linux commands passed from a clean path with spaces.
The 5,969-package graph and 5,968 Linux recipes add this leaf and its
commands. The package has no repository dependency or fixture input.
