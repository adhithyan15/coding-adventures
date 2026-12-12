# NAND Cell Block Erase (Go)

This package groups 1–128 ordered DB03c2 word lines under one bounded erase
count. A successful erase resets every cell and its consumed marker in a new
value, preserving each cell's voltage configuration and every older block.
The block count advances only after all lines erase successfully.

```go
block, err := nandcellblockerase.New(lines, completedErases, maximumErases)
if err != nil {
    return err
}
next, err := block.Erase()
if err != nil {
    return err
}
block = next
```

An exhausted budget returns the original block and `ErrEraseLimit`. The model
counts an erase even when the cells were already blank, matching DB01's
block-level wear accounting. `Inspect` returns a detached line slice.

Run `BUILD` with Go 1.26.1. `tools/check_mutations.py` runs focused overlays for
partial erasure, a retained word-line marker, and changing wear on refusal.
