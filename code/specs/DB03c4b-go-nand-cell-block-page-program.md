# DB03c4b — Program one page in the modeled NAND block

Apply one word-line program to the selected page in a retained block.
The returned block keeps the original order, other word lines, and wear
counts. This composes with block erase and selected-page sense to support
small page histories against DB01.
[Word-line programming](DB03c2-go-nand-word-line-program.md) · [Block erase](DB03c3-go-nand-cell-block-erase.md)

## Native boundary

Add the pure package `nand-cell-block-page-program`.

```go
func Program(block nandcellblockerase.Block, page int64, payload byte) (nandcellblockerase.Block, error)
```

Inspect the source block. Return the input block and the exact lower
error on inspection refusal. Check page in the observed line range.
Return the input and `ErrPage` on an invalid address. Program the
selected word line once with the existing `Program` and forward its
exact refusal with the input block. A valid payload contains one byte.

On success replace only the selected line in the detached observed
slice. Construct a block with the exact original completed count and
maximum. Forward its exact refusal with the input block. The block's
erase budget applies to erasing. This operation retains the counts,
including at their ceiling. The source block and earlier observations
remain usable throughout the operation.

## Evidence

Compare full retained block values with an independent byte and marker
model and a real one-byte-page DB01 block. Cross every payload at several
page positions and verify exact selected and unaffected rows. Include
`0xff` marker consumption, a second write refusal, reordered histories,
invalid addresses and their precedence, zero block, zero and exhausted
erase budgets, earlier snapshot ownership, and erase followed by a new
valid write. Use lower tests for voltage and threshold semantics.

Keep named controls for programming the wrong row, dropping the
consumed marker, and spending wear during program. Run both recipes,
offline tidy, native race/vet, 100,000 guided inputs, Linux/386 execution,
and Windows AMD64 compilation.
