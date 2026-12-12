# DB03c1 — Read one byte across eight NAND bit lines

One word line selects the same cell ordinal across eight parallel NAND
strings. Sense each string through the existing selected-cell and pass-gate
model, then pack the observed bits into one byte. This provides the read
boundary for joining the cell and string models to the DB01 byte contract.
[Series string sense](DB03b-go-nand-slc-string.md)

## Native boundary

Add the pure Go package `nand-word-line-byte`.

```go
const BitLines = 8

type Observation struct {
    Byte byte
    Strings [BitLines]nandslcstring.Observation
}

func Sense(strings [BitLines][]nandslccell.Cell, wordLine int64, passMilliVolts int64) (Observation, error)
```

All eight strings must have equal width from 1 through 128. Validate the
entire width shape before reading any string. Return a zero observation
and `ErrStringShape` for any shape refusal. Use the existing string sense
in bit-line order 0 through 7. Each string gets the same word-line ordinal
and pass gate voltage. A refused string returns zero observation and the
exact lower error. The string API owns word-line and voltage precedence
and the error for an unconfigured cell.

On success string i contributes `Bit` to bit i of `Byte` and its full
lower diagnostics to `Strings[i]`. The result owns its values. Keep all
input cells and strings unchanged. A string reporting a selected bit of
one and `HasPassBlock` yields a zero bit in the packed byte. When all pass
transistors conduct the packed result contains the eight individual cell
read bits in DB01 order.

## Evidence

Enumerate all 256 selected bit patterns across multiple word-line and
string widths with full pass conduction. Compare independent packing and
selected states and compare one-byte reads with real Go DB01 program and
read. Cross a programmed selected cell on each bit line with an unselected
pass cutoff on each bit line, including when both happen on the same line.
Check exactly which output bits change and that the pass-block diagnostic
names the lowest blocking ordinal. Check varying selected ordinal, 1- and 128-cell width,
unequal widths, mismatches preceding other errors, voltage and index
refusals, unconfigured cells across bit lines, zero observations on
errors, and unchanged caller state.

Keep named controls for reversed bit order, using different word lines
between strings, and packing the selected cell bit past a cutoff.
Run both native recipes, offline tidy, race, vet, 100,000 structured guided
inputs, Linux/386 execution and Windows AMD64 compilation.
