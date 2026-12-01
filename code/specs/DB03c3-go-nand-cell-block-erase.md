# DB03c3 — Erase one block of modeled NAND word lines

All cells in a NAND block share an erase scope. Reset each word line's
retained charge and consumed-program marker and spend one erase cycle
when the configured budget permits it.
[Word-line programming](DB03c2-go-nand-word-line-program.md) · [Byte-level NAND](DB01b-nand-flash-go.md)

## Native boundary

Add `nand-cell-block-erase` with an opaque value for one ordered block.

```go
type Block struct { /* detached lines and wear */ }

type Observation struct {
    Lines []nandwordlineprogram.WordLine
    CompletedErases uint64
    MaximumErases uint64
}

func New(lines []nandwordlineprogram.WordLine, completedErases, maximumErases uint64) (Block, error)
func (block Block) Inspect() (Observation, error)
func (block Block) Erase() (Block, error)
```

`New` checks line count from 1 through 128, then wear. Maximum is at
most `2^53−1` and completed count is at most maximum. Refusals return a
zero block and `ErrLineCount` or `ErrWear`. Next inspect each line in
order. A lower refusal returns zero block and its exact error. Used lines
retain their cells and markers. The resulting block owns the input slice's
ordered values. `Inspect` returns a detached slice, the count, and maximum.

The zero block returns zero results with `ErrUnconfigured`. `Erase` checks
budget before changing any value. At the ceiling return the input block
and `ErrEraseLimit`. Otherwise inspect each line, use the cell erase
transition within its retained configuration, then recreate that line with
its erased cells and clear marker. A lower refusal returns the input block
and its exact error. Publish the new full set of lines together with a
one-count increment after all succeed. Erasing already blank cells still
spends a block cycle. Preserve older block values and observations.

## Evidence

Compare the entire block after every stage with an independent model and a
one-byte-page DB01 device using the same wear limits. Include fresh lines,
used all-ones lines, all-zero lines, and patterned pages among the other
rows. Cover empty and excessive geometry, zero or exhausted budgets,
latest portable maximum, line refusal after earlier valid rows, repeat
blank erase, exact wear increments, charge configuration and snapshot
ownership. Cross bounded histories through reuse and refused budget.

Keep named controls for partial block erase, retaining a program marker,
and spending wear on refusal. Run both recipes, offline tidy, race, vet,
100,000 guided inputs, Linux/386 execution and Windows AMD64 compilation.
