# nand-word-line-byte (Go)

This package reads one selected cell ordinal across eight parallel SLC NAND
strings and packs the result as one byte. It composes the existing
`nand-slc-string.Sense` call, preserving each line's selected bit and pass-cut
diagnostics.

```go
var strings [nandwordlinebyte.BitLines][]nandslccell.Cell
// Fill each string with the same number of configured cells.
observation, err := nandwordlinebyte.Sense(strings, 3, 3500)
if err != nil {
    panic(err)
}
fmt.Printf("byte=%08b\n", observation.Byte)
```

All eight strings must have equal widths from 1 through 128. `Sense` checks the
entire shape before reading bit line zero. On a valid shape it scans bit lines
in order and returns the exact first lower error with a zero observation. The
same word-line ordinal and pass voltage are applied to each string. String bit
`i` maps to byte bit `i`, as in DB01.

A selected cell that reads as one still contributes zero if an unselected
pass cell blocks its string. The `Strings` array preserves both the selected
cell bit and the lowest pass-block index so callers can inspect that result.
The input slices and cells are not retained or modified.

## Validation

Run the commands in `BUILD` from this module directory with Go 1.26.1. The
coverage-guided matrix is:

```sh
go test -run=^$ -fuzz=FuzzWordLineAgainstMatrixModel -fuzztime=100000x -parallel=1
```

Named controls run separately:

```sh
python3 tools/check_mutations.py
```
