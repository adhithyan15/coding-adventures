# DB03b — Sense one selected cell in a NAND flash string

Arrange binary cells in one series conduction path. Apply the cell's read
gate voltage at the selected position and a common pass gate voltage at
the other positions. The string conducts when all positions conduct.
This models logical sensing in an idealized NAND string and makes pass
voltage a visible input. Word-line addressing across strings, array page
buffers, and analog current are later layers.
[Single SLC cell](DB03a-go-nand-slc-cell.md)

## Native boundary

Add the pure Go package `nand-slc-string` on top of `nand-slc-cell` and
the same transistor predicate admitted for the cell.

```go
type Observation struct {
    SelectedBit    byte
    Bit            byte
    HasPassBlock   bool
    FirstPassBlock int64
}

func Sense(cells []nandslccell.Cell, selected int64, passMilliVolts int64) (Observation, error)
```

Check string width 1 through 128, then the selected index, then pass
voltage 0 through 5000 mV. Return a zero `Observation` and the exact
`ErrWidth`, `ErrSelectedIndex`, or `ErrPassVoltage` on refusal. The string
width and voltage bounds are teaching-model limits.

Each cell must be configured. Return the exact lower error and a zero
observation if any element refuses, even when a preceding cell blocks
conduction. Read the selected position using its existing `ReadBit`.
For each unselected position use its stored threshold and Go NMOS
`IsConducting`. Convert both gate and threshold to volts by dividing
millivolts by `1000.0`. At equality the pass transistor conducts.

If any unselected position cuts off, report `HasPassBlock` and the
lowest such index in `FirstPassBlock`. The string `Bit` is then zero.
When all unselected positions conduct, `Bit` equals `SelectedBit` and
the pass-block fields are zero. With a one-cell string, its read bit
also gives the string bit for every admitted pass voltage. The call
has value semantics and retains no part of the input slice.

## Evidence

Cross widths 1 through 8, every binary charge assignment, each selected
index, and pass voltages below, at, and above the two configured thresholds
of the teaching fixture. Compare with an independent series model that
uses integer voltages. Include heterogeneous cell thresholds, a valid
cutoff at index zero, first-of-several cutoff, a programmed selected cell
with full pass conduction, 128-cell boundary, unconfigured elements amid
cutoff and exact argument precedence. Check stable input before and after.

Keep named controls for bypassing an unselected cutoff, using strict
inequality at pass equality, and applying pass voltage to the selected
cell. Run both native recipes, offline tidy, race, vet, 100,000 guided
inputs, Linux/386 execution, and Windows AMD64 compilation.
