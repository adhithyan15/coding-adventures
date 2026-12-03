# DB03c4a — Read a page from the modeled NAND block

Read one selected word line from the retained erase block. Each cell
position across the block forms one string. Project the block's ordered
word lines into their eight strings and use the existing selected
word-line read to sense and pack one byte.
[Word-line sense](DB03c1-go-nand-word-line-byte.md) · [Block erase](DB03c3-go-nand-cell-block-erase.md)

## Native boundary

Add the pure package `nand-cell-block-page-read`.

```go
func Read(block nandcellblockerase.Block, page int64, passMilliVolts int64) (nandwordlinebyte.Observation, error)
```

Inspect the block first and forward its exact error with a zero result.
The page must be in the observed word-line range. Return `ErrPage` and
zero result on an invalid address. Inspect the ordered word lines and
copy cell i from word line p to string i at ordinal p. Forward any exact
lower inspection error with zero result. Call the existing byte-sense
operation with the requested page ordinal and pass voltage. Return its
exact result and error. The caller retains the original block, media
markers, cell states, and wear. The read returns only owned values.

With full pass conduction, byte bits match DB01 for the same one-byte
pages. Lower pass diagnostics identify each line that is blocked by
an unselected cell, including when the selected cell itself reads one.
The consumed program marker remains distinct from the byte value.

## Evidence

Compare all 256 payload patterns stored at selected positions across
multiple block widths to a real Go DB01 block. Include actual
program-once word-line construction, a used all-ones page, whole-block
erase, heterogeneous cell thresholds, and unchanged read snapshots.
Compare a nontrivial multiword-line layout with independent column
transposition, including different blocked strings and known lowest
blockers. Check every page at width 128, negative and high addresses,
zero block, voltage precedence, and exact lower diagnostics. Keep controls
for transposing rows incorrectly, losing the selected ordinal, and
retaining a selected one despite a cutoff. Run both recipes, offline tidy,
native race/vet, 100,000 guided inputs, Linux/386, and Windows AMD64 compile.
